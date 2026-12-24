//! The steps of REC-09, REC-12, REC-19 and ADM-05 that phase 6 of plan
//! 2609292012 carries: content above the payload threshold goes to the
//! payload store under a name that confirms no guess, transcript lines
//! are appended in transcript order with their transcript timestamps
//! kept as metadata, `parinn verify` and `parinn status` report each
//! writer chain ended without a closed segment, and `parinn status`
//! exits 3 on a store of a newer schema version, leaving it unchanged.
//! REC-21's steps: `parinn verify` refuses a segment of an unsupported
//! format version each time, records it once in the device seat and
//! leaves it as it was.
//!
//! `@REC-12` stays pending: its last step runs `parinn event expand`,
//! the principal's recall (phase 13). `@REC-19`'s other steps need the
//! live MCP server (phase 10) and seals (M7); `@ADM-05`'s `parinn
//! migrate` and its backup are M3's. Those steps are unbound.

use std::fs;
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};

use ::record::commitment::{CommitmentKey, commit};
use ::record::digest::{Digest, RecordDigest};
use ::record::event::{EventKind, Provenance};
use ::record::id::{Address, WriterId};
use administration::node::Node;
use audit::log::Log;
use cucumber::{given, then, when};
use key::KeyError;
use key::random::{Entropy, OsEntropy};
use serde_json::{Value, json};
use store::payload::{self, Disk, OsDisk};
use store::{NewEvent, Store, Stored};
use testkit::TempDir;

use crate::World;
use crate::administration::configure;
use crate::erasure::{expect_success, person_runs, recall_all};
use crate::record::{first_start, home, last_run, run_core};
use crate::record_search::call_tool;
use crate::record_transcript::{recorded_call, transcript_events};
use crate::security_redaction::{append, transcript};

/// What the store steps track: the marker each sized tool result's
/// output repeats, by its size in KiB.
#[derive(Debug, Default)]
pub struct StoreSteps {
    markers: Vec<(u64, String)>,
    /// The act whose payload file a step deleted.
    unread: Option<Address>,
    /// The bytes of `store.db` before the step that must leave it be.
    before: Option<Vec<u8>>,
    /// The writer a step left with an open segment.
    open: Option<WriterId>,
    /// REC-21's writer of a supported and a refused segment.
    refused: Option<WriterId>,
    /// The refused segment's rows before the runs.
    refused_rows: Vec<String>,
    /// Each `parinn verify` run's exit code and stderr, with the device
    /// seat's refusal events and every event's count after it.
    runs: Vec<(Option<i32>, String, usize, usize)>,
}

fn steps(w: &mut World) -> &mut StoreSteps {
    w.section::<StoreSteps>()
}

/// The text of a tool result `kib` KiB long, made of `marker`.
fn output(marker: &str, kib: u64) -> String {
    let mut text = String::new();
    while (text.len() as u64) < kib << 10 {
        text.push_str(marker);
        text.push(' ');
    }
    text.truncate((kib << 10) as usize);
    text
}

#[given(
    regex = r#"^"([^"]+)" contains a Bash tool result of (\d+) KiB and one of (\d+) KiB, against the default 8 KiB threshold$"#
)]
fn sized_results(w: &mut World, name: String, big: u64, small: u64) -> Result<(), String> {
    let (call, result) = recorded_call("Bash")?;
    for kib in [big, small] {
        let marker = format!("payload-{kib}-kib");
        let mut line = result.clone();
        line["message"]["content"][0]["content"] = json!(output(&marker, kib));
        if let Some(r) = line.get_mut("toolUseResult") {
            *r = json!({"stdout": "", "stderr": "", "interrupted": false});
        }
        append(w, &name, &call)?;
        append(w, &name, &line)?;
        steps(w).markers.push((kib, marker));
    }
    Ok(())
}

/// The event holding the tool result of `kib` KiB, with its writer.
fn sized_event(w: &mut World, kib: u64) -> Result<(WriterId, Stored), String> {
    let marker = steps(w)
        .markers
        .iter()
        .find(|(k, _)| *k == kib)
        .map(|(_, m)| m.clone())
        .ok_or_else(|| format!("no step added a tool result of {kib} KiB"))?;
    transcript_events(w)?
        .into_iter()
        .find(|(_, e)| {
            e.content
                .as_ref()
                .and_then(|c| c["text"].as_str())
                .is_some_and(|t| t.contains(&marker))
        })
        .ok_or_else(|| format!("no event holds the tool result of {kib} KiB"))
}

/// The unkeyed digests a reader off this node could compute from a
/// guess at `content`.
fn guesses(content: &Value) -> Result<Vec<String>, String> {
    let canonical = ::record::canonical::encode(content).map_err(|e| e.to_string())?;
    let text = content["text"].as_str().unwrap_or_default();
    Ok([canonical.as_bytes(), text.as_bytes()]
        .iter()
        .map(|b| Digest::of(&[b]).to_hex())
        .collect())
}

#[then(
    regex = r"^the (\d+) KiB content is stored in the payload store under a name from which no one off this node can confirm a guess at the content, and its event carries a preview of at most 512 bytes, the payload reference and the commitment$"
)]
fn stored_as_payload(w: &mut World, kib: u64) -> Result<(), String> {
    let (_, event) = sized_event(w, kib)?;
    let reference = event
        .payload
        .clone()
        .ok_or("the event keeps its content inline")?;
    let content = event.content.clone().ok_or("the event holds no content")?;
    let key = event.commitment_key.clone().ok_or("no commitment key")?;
    let file = home(w)?.root().join("payloads").join(&reference.name);
    let held = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let canonical = ::record::canonical::encode(&content).map_err(|e| e.to_string())?;
    let checks = [
        (
            held == canonical,
            "the payload is the content's canonical encoding",
        ),
        (
            reference.name == payload::name(&key),
            "the name is keyed by the event's commitment key",
        ),
        (
            !guesses(&content)?.contains(&reference.name),
            "the name is no digest of the content",
        ),
        (
            reference.preview.len() <= 512,
            "the preview is at most 512 bytes",
        ),
        (
            reference.size == canonical.len() as u64,
            "the reference names its size",
        ),
        (
            commit(&key, &content).is_ok_and(|c| c == event.link.header.commitment),
            "the commitment covers the whole content",
        ),
    ];
    match checks.iter().find(|(ok, _)| !ok) {
        None => Ok(()),
        Some((_, what)) => Err(format!("not so: {what}")),
    }
}

#[then(regex = r"^the (\d+) KiB content is stored inline in its event$")]
fn stored_inline(w: &mut World, kib: u64) -> Result<(), String> {
    let (_, event) = sized_event(w, kib)?;
    if event.payload.is_none() && event.content.is_some() {
        return Ok(());
    }
    Err(format!("the {kib} KiB content went to the payload store"))
}

#[then(
    regex = r"^nothing in an export lets a reader off this node confirm a guess at the content from a payload name$"
)]
fn no_guess_from_a_name(w: &mut World) -> Result<(), String> {
    // M1 has no export; what one would carry of a payload is its name.
    // Ingesting the same content again must give it another name, and
    // no name may be a digest a guess at the content gives. A source
    // read again records nothing new (REC-03), so the same lines are
    // ingested as another transcript, in a directory of their own.
    let (_, first) = sized_event(w, 20)?;
    let source = transcript(w, "main-run")?;
    let dir = w.home.join(".claude").join("projects").join("-w-copy");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let copy = dir.join("main-run.jsonl");
    std::fs::copy(&source, &copy).map_err(|e| e.to_string())?;
    let path = copy.display().to_string();
    run_core(w, &["ingest", "--path", &path], None)?;
    let named: Vec<(String, Value)> = transcript_events(w)?
        .into_iter()
        .filter_map(|(_, e)| Some((e.payload?.name, e.content?)))
        .filter(|(_, c)| Some(c) == first.content.as_ref())
        .collect();
    if named.len() != 2 || named[0].0 == named[1].0 {
        return Err(format!(
            "the same content ingested twice holds the names {:?}",
            named.iter().map(|(n, _)| n).collect::<Vec<_>>()
        ));
    }
    for (name, content) in &named {
        if guesses(content)?.contains(name) {
            return Err(format!(
                "the payload name {name} is a digest of the content"
            ));
        }
    }
    Ok(())
}

/// A disk that records each payload operation, then makes it.
#[derive(Clone, Default)]
struct Recording(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl Recording {
    fn note(&self, what: String) {
        if let Ok(mut ops) = self.0.lock() {
            ops.push(what);
        }
    }
}

/// A path's last component.
fn last(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Disk for Recording {
    fn write_synced(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.note(format!("write and fsync {}", last(path)));
        OsDisk.write_synced(path, bytes)
    }
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.note(format!("rename {} to {}", last(from), last(to)));
        OsDisk.rename(from, to)
    }
    fn sync_dir(&self, dir: &Path) -> std::io::Result<()> {
        self.note(format!("fsync {}", last(dir)));
        OsDisk.sync_dir(dir)
    }
    fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        OsDisk.read(path)
    }
    fn remove(&self, path: &Path) -> std::io::Result<()> {
        OsDisk.remove(path)
    }
}

#[then(regex = r"^each payload was written to a temporary file, fsynced, then renamed into place$")]
fn written_atomically(w: &mut World) -> Result<(), String> {
    let dir = home(w)?.root().join("payloads");
    let left: Vec<String> = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter(|n| n.starts_with('.'))
        .collect();
    if !left.is_empty() {
        return Err(format!("the payload store keeps temporary files {left:?}"));
    }
    // The steps the store takes for the same content, recorded through
    // the disk it writes with, in a scratch store.
    let (_, event) = sized_event(w, 20)?;
    let scratch = TempDir::new().map_err(|e| e.to_string())?;
    let ops = Recording::default();
    let mut store = Store::open(&scratch.path().join("store.db"))
        .map_err(|e| e.to_string())?
        .with_disk(Box::new(ops.clone()));
    let key = event.commitment_key.clone().ok_or("no commitment key")?;
    let name = payload::name(&key);
    let new = NewEvent {
        kind: event.link.header.kind,
        provenance: event.link.header.provenance.clone(),
        content: event.content.clone().ok_or("no content")?,
        commitment_key: key,
        transcript_timestamp: None,
    };
    store
        .append(WriterId::derive(&[1; 32]), &[new])
        .map_err(|e| e.to_string())?;
    let made = ops.0.lock().map_err(|e| e.to_string())?.clone();
    let want = [
        format!("write and fsync .tmp-{name}"),
        format!("rename .tmp-{name} to {name}"),
        "fsync payloads".to_owned(),
    ];
    if made == want {
        return Ok(());
    }
    Err(format!("the store wrote its payload by {made:?}"))
}

#[when(
    regex = r#"^the person's configuration sets "payload\.threshold_bytes" to (\d+) and the person quarantines "([^"]+)"$"#
)]
fn quarantined_above_threshold(w: &mut World, bytes: u64, run: String) -> Result<(), String> {
    configure(w, &format!("[payload]\nthreshold_bytes = {bytes}\n"))?;
    let add = format!("quarantine add --run {run} --reason 'suspect content'");
    person_runs(w, &add)?;
    expect_success(w, "parinn quarantine add")
}

/// The payload file of the act recording the person's quarantine, with
/// the act's address.
fn quarantine_act_payload(w: &World) -> Result<(PathBuf, Address), String> {
    let home = home(w)?;
    let store = Store::open(&home.store()).map_err(|e| e.to_string())?;
    let node = Node::find(&home, &store).map_err(|e| e.to_string())?;
    let act = store
        .log(node.device_writer())
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|s| {
            s.content
                .as_ref()
                .is_some_and(|c| c["act"] == "quarantine_add")
        })
        .ok_or("the device seat recorded no quarantine")?;
    let reference = act.payload.ok_or("the act keeps its content inline")?;

    Ok((
        home.root().join("payloads").join(reference.name),
        act.link.header.address,
    ))
}

/// The writers of the run `name`.
fn writers_of(w: &World, name: &str) -> Result<Vec<WriterId>, String> {
    let store = Store::open(&home(w)?.store()).map_err(|e| e.to_string())?;
    let writers: Vec<WriterId> = store
        .ingested_runs()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|run| run.harness_session == name)
        .map(|run| run.writer)
        .collect();
    if writers.is_empty() {
        return Err(format!("no run {name:?} was ingested"));
    }

    Ok(writers)
}

#[then(
    regex = r#"^the content of the act recording the quarantine is stored in the payload store, and recall returns a quarantine marker and no event of "([^"]+)"$"#
)]
fn quarantine_is_read_back(w: &mut World, run: String) -> Result<(), String> {
    let (payload, _) = quarantine_act_payload(w)?;
    if !payload.is_file() {
        return Err(format!("{} is no payload file", payload.display()));
    }
    for writer in writers_of(w, &run)? {
        let seen = recall_all(w, writer)?;
        if !seen.items.is_empty() || !seen.quarantined(1) {
            return Err(format!("recall returned {:?} of {writer}", seen.items));
        }
    }

    Ok(())
}

#[when(regex = r"^that act's payload file is deleted$")]
fn quarantine_act_payload_deleted(w: &mut World) -> Result<(), String> {
    let (payload, address) = quarantine_act_payload(w)?;
    steps(w).unread = Some(address);
    fs::remove_file(&payload).map_err(|e| format!("{}: {e}", payload.display()))
}

#[then(
    regex = r#"^recall is refused and "parinn quarantine list" fails, neither counting the quarantine as absent$"#
)]
fn unread_quarantine_is_an_error(w: &mut World) -> Result<(), String> {
    let writer = writers_of(w, "main-run")?[0];
    let answer = call_tool(w, "event_get", json!({"address": format!("{writer}:1")}))?;
    // The act stands in the device seat's log, which recall reads for the
    // key set before it reads the quarantine set.
    if !answer.is_error || answer.text != "the record cannot be read: run parinn verify" {
        return Err(format!("recall answered {}", answer.text));
    }
    let unread = steps(w).unread.ok_or("no step deleted a payload file")?;
    run_core(w, &["quarantine", "list"], None)?;
    let out = last_run(w)?;
    let said = String::from_utf8_lossy(&out.stderr);
    if out.status.success() || !said.contains(&unread.to_string()) {
        return Err(format!(
            "parinn quarantine list exited {} and did not fail on {unread}: {said}",
            out.status
        ));
    }

    Ok(())
}

/// A transcript line of the run `n`, with `timestamp` when given.
fn timed_line(n: u64, timestamp: Option<&str>) -> Value {
    let mut line = json!({
        "type": "user",
        "message": {"role": "user", "content": format!("line {n}")},
        "uuid": format!("u{n}"),
    });
    if let Some(t) = timestamp {
        line["timestamp"] = json!(t);
    }
    line
}

/// The transcript timestamp the scenario gives line `n`: a minute apart,
/// line 11 before line 10.
fn timestamp_of(n: u64) -> Option<String> {
    let minute = match n {
        12 => return None,
        11 => 9,
        10 => 11,
        n => n,
    };
    Some(format!("2026-10-17T12:{minute:02}:00.000Z"))
}

#[given(regex = r#"^the timestamp of line 11 of "([^"]+)" is earlier than that of line 10$"#)]
fn out_of_order(w: &mut World, name: String) -> Result<(), String> {
    for n in 1..=11 {
        append(w, &name, &timed_line(n, timestamp_of(n).as_deref()))?;
    }
    Ok(())
}

#[given(regex = r#"^line 12 of "([^"]+)" carries no timestamp$"#)]
fn without_timestamp(w: &mut World, name: String) -> Result<(), String> {
    append(w, &name, &timed_line(12, None))
}

/// The events of the scenario's one transcript, in seq order, each with
/// the line number its content names.
fn lines(w: &World) -> Result<Vec<(u64, Stored)>, String> {
    let mut events = transcript_events(w)?;
    events.sort_by_key(|(_, e)| e.link.header.address.seq);
    events
        .into_iter()
        .map(|(_, e)| {
            let n = e
                .content
                .as_ref()
                .and_then(|c| c["line"].as_u64())
                .ok_or("an event names no line")?;
            Ok((n, e))
        })
        .collect()
}

#[then(regex = r#"^the events of "([^"]+)" have seq in the order of their transcript lines$"#)]
fn seq_in_line_order(w: &mut World, _name: String) -> Result<(), String> {
    let numbers: Vec<u64> = lines(w)?.iter().map(|(n, _)| *n).collect();
    if numbers == (1..=12).collect::<Vec<_>>() {
        return Ok(());
    }
    Err(format!("by seq, the events hold lines {numbers:?}"))
}

#[then(regex = r"^each event whose line carries a timestamp keeps it as metadata$")]
fn timestamps_kept(w: &mut World) -> Result<(), String> {
    for (n, event) in lines(w)? {
        if let Some(want) = timestamp_of(n)
            && event.transcript_timestamp.as_deref() != Some(want.as_str())
        {
            return Err(format!(
                "line {n} keeps {:?}, not {want}",
                event.transcript_timestamp
            ));
        }
    }
    Ok(())
}

#[then(regex = r"^the event of line (\d+) carries no transcript timestamp$")]
fn no_timestamp(w: &mut World, line: u64) -> Result<(), String> {
    let found = lines(w)?.into_iter().find(|(n, _)| *n == line);
    match found {
        Some((_, e)) if e.transcript_timestamp.is_none() => Ok(()),
        Some((_, e)) => Err(format!("line {line} carries {:?}", e.transcript_timestamp)),
        None => Err(format!("no event holds line {line}")),
    }
}

/// A seeded random source: the same seed gives the same keys, the same
/// commitment keys and so the same writer id and chain.
struct Seeded(u64);

impl Entropy for Seeded {
    fn fill<'b>(&mut self, buf: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], KeyError> {
        let next = |_| {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (self.0 >> 33) as u8
        };
        let bytes: Vec<u8> = (0..buf.len()).map(next).collect();
        Ok(buf.write_copy_of_slice(&bytes))
    }
}

/// The writer id and chain head an ingest of `transcript` gives in a
/// fresh home under `dir`, its random source seeded with `seed`.
fn seeded_ingest(
    dir: &Path,
    transcript: &Path,
    seed: u64,
) -> Result<(WriterId, RecordDigest), String> {
    let home = administration::home::Home::locate(Some(dir.join(".parinn").as_os_str()), None)
        .map_err(|e| e.to_string())?;
    let redactor = redaction::Redactor::new(&[]).map_err(|e| e.to_string())?.0;
    let ingested = ingest::ingest_path(&home, transcript, &redactor, &mut Seeded(seed))
        .map_err(|e| e.to_string())?;
    let store = Store::open(&home.store()).map_err(|e| e.to_string())?;
    let head = store
        .log(ingested.writer)
        .map_err(|e| e.to_string())?
        .last()
        .map(|s| s.link.hash)
        .ok_or("the ingest recorded nothing")?;
    Ok((ingested.writer, head))
}

#[then(
    regex = r#"^a second fresh home that ingests "([^"]+)" under the same writer id derives the same chain head hash$"#
)]
fn same_chain_head(w: &mut World, name: String) -> Result<(), String> {
    let path: PathBuf = transcript(w, &name)?;
    let (a, b) = (
        TempDir::new().map_err(|e| e.to_string())?,
        TempDir::new().map_err(|e| e.to_string())?,
    );
    let first = seeded_ingest(a.path(), &path, 7)?;
    let second = seeded_ingest(b.path(), &path, 7)?;
    if first == second {
        return Ok(());
    }
    Err(format!(
        "two fresh homes ingesting under writer ids {} and {} derive heads {} and {}",
        first.0, second.0, first.1, second.1
    ))
}

#[given(regex = r"^another writer whose chain ended without a closed segment$")]
fn ended_open(w: &mut World) -> Result<(), String> {
    let dir = w.home.join(".claude/projects/open");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("open.jsonl");
    fs::write(&path, "{\"type\":\"user\"}\n").map_err(|e| e.to_string())?;
    run_core(
        w,
        &["ingest", "--path", &path.display().to_string(), "--json"],
        None,
    )?;
    let report: Value = serde_json::from_slice(&last_run(w)?.stdout).map_err(|e| e.to_string())?;
    let writer = report["writer"]
        .as_str()
        .and_then(|t| WriterId::parse(t).ok())
        .ok_or("ingest named no writer")?;
    // The writer appends once more and stops before it closes its
    // segment, as a killed one would.
    let mut store = Store::open(&home(w)?.store()).map_err(|e| e.to_string())?;
    let new = NewEvent {
        kind: ::record::event::EventKind::UnparsedLine,
        provenance: ::record::event::Provenance::Unparsed,
        content: json!({"line": 2, "text": "cut short"}),
        commitment_key: ::record::commitment::CommitmentKey::from_bytes([9; 32]),
        transcript_timestamp: None,
    };
    store
        .append_open(writer, &[new])
        .map_err(|e| e.to_string())?;
    steps(w).open = Some(writer);
    Ok(())
}

#[then(
    regex = r#"^"parinn verify" and "parinn status" each report the other writer's chain as ended without a closed segment$"#
)]
fn reported_open(w: &mut World) -> Result<(), String> {
    let writer = steps(w)
        .open
        .ok_or("no step left a writer's segment open")?
        .to_string();
    for (args, pointer) in [
        (["verify", "--json"], "/open_segments"),
        (["status", "--json"], "/segments/open"),
    ] {
        run_core(w, &args, None)?;
        let out = last_run(w)?;
        let report: Value =
            serde_json::from_slice(&out.stdout).map_err(|e| format!("parinn {}: {e}", args[0]))?;
        let named = report
            .pointer(pointer)
            .and_then(Value::as_array)
            .is_some_and(|open| open.iter().any(|s| s["writer"] == writer.as_str()));
        if !out.status.success() || !named {
            return Err(format!("parinn {} reports {report}", args[0]));
        }
    }
    Ok(())
}

#[given(regex = r"^derived artifacts whose schema version is newer than this node supports$")]
fn newer_schema(w: &mut World) -> Result<(), String> {
    let home = first_start(w)?;
    let path = home.store();
    let conn = rusqlite::Connection::open(&path).map_err(|e| e.to_string())?;
    conn.execute_batch(
        "PRAGMA journal_mode = DELETE; UPDATE meta SET value = '99' WHERE key = 'schema_version'",
    )
    .map_err(|e| e.to_string())?;
    drop(conn);
    steps(w).before = Some(fs::read(&path).map_err(|e| e.to_string())?);
    Ok(())
}

#[given(regex = r"^a segment whose format version is newer than this node supports$")]
fn newer_segment(w: &mut World) -> Result<(), String> {
    let home = home(w)?;
    if !home.store().exists() {
        first_start(w)?;
    }
    let conn = rusqlite::Connection::open(home.store()).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE segments SET format_version = 2 WHERE first_seq = 1",
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[then(regex = r"^the derived artifacts are unchanged$")]
fn unchanged(w: &mut World) -> Result<(), String> {
    let path = home(w)?.store();
    let before = steps(w)
        .before
        .clone()
        .ok_or("no step kept the store as it stood")?;
    if fs::read(&path).map_err(|e| e.to_string())? == before {
        return Ok(());
    }
    Err("the store changed".to_owned())
}

/// The transcript line numbers `parinn event expand` printed, in order
/// of appearance: each recalled item's text names its line's content.
fn printed_lines(text: &str) -> Vec<u64> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("{\"message\":{\"content\":\"line "))
        .filter_map(|rest| rest.split('"').next()?.parse().ok())
        .collect()
}

#[then(regex = r#"^"parinn event expand" returns line 10 before line 11$"#)]
fn expand_in_order(w: &mut World) -> Result<(), String> {
    crate::record::run_core_at_terminal(w, &["event", "expand", "A1:10-11"])?;
    let text = String::from_utf8_lossy(&last_run(w)?.stdout).into_owned();
    let printed = printed_lines(&text);
    if printed == [10, 11] {
        return Ok(());
    }
    Err(format!("event expand printed lines {printed:?}: {text}"))
}

#[given(
    regex = r"^a writer log containing a segment of a format version this node supports and a segment of format version 99$"
)]
fn two_segments(w: &mut World) -> Result<(), String> {
    let home = first_start(w)?;
    let mut store = Store::open(&home.store()).map_err(|e| e.to_string())?;
    let node = Node::find(&home, &store).map_err(|e| e.to_string())?;
    let writer = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .map_err(|e| e.to_string())?
        .writer;
    for line in 1..=2 {
        let new = NewEvent {
            kind: EventKind::UnparsedLine,
            provenance: Provenance::Unparsed,
            content: json!({"line": line, "text": "segment-content-marker"}),
            commitment_key: CommitmentKey::from_bytes(
                key::random::draw(&mut OsEntropy).map_err(|e| e.to_string())?,
            ),
            transcript_timestamp: None,
        };
        store.append(writer, &[new]).map_err(|e| e.to_string())?;
    }
    drop(store);
    let conn = rusqlite::Connection::open(home.store()).map_err(|e| e.to_string())?;
    let changed = conn
        .execute(
            "UPDATE segments SET format_version = 99 WHERE writer = ?1 AND first_seq = 2",
            [writer.to_string()],
        )
        .map_err(|e| e.to_string())?;
    if changed != 1 {
        return Err(format!("{changed} segments start at seq 2"));
    }
    drop(conn);
    steps(w).refused = Some(writer);
    steps(w).refused_rows = refused_rows(w)?;
    Ok(())
}

/// The refused segment as `store.db` holds it: its segment row and the
/// rows of its events.
fn refused_rows(w: &mut World) -> Result<Vec<String>, String> {
    let writer = steps(w).refused.ok_or("no step made the writer")?;
    let conn = rusqlite::Connection::open(home(w)?.store()).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for query in [
        "SELECT * FROM segments WHERE writer = ?1 AND first_seq = 2",
        "SELECT * FROM events WHERE writer = ?1 AND seq >= 2 ORDER BY seq",
    ] {
        let mut statement = conn.prepare(query).map_err(|e| e.to_string())?;
        let columns = statement.column_count();
        let found = statement
            .query_map([writer.to_string()], |r| {
                let values: Result<Vec<rusqlite::types::Value>, _> =
                    (0..columns).map(|i| r.get(i)).collect();
                Ok(format!("{:?}", values?))
            })
            .map_err(|e| e.to_string())?;
        for row in found {
            rows.push(row.map_err(|e| e.to_string())?);
        }
    }
    // The store keeps a segment's events in no file of its own; the
    // payload files its events may name are compared too.
    let payloads = home(w)?.root().join("payloads");
    if payloads.exists() {
        let mut files = Vec::new();
        crate::security_redaction::home_files(&payloads, &mut files)?;
        files.sort();
        rows.extend(files.iter().map(|f| format!("{f:?}")));
    }
    Ok(rows)
}

/// The device seat's segment refusal events, and how many events the
/// record holds.
fn refusal_events(w: &World) -> Result<(Vec<Stored>, usize), String> {
    let home = home(w)?;
    let store = Store::open(&home.store()).map_err(|e| e.to_string())?;
    let node = Node::find(&home, &store).map_err(|e| e.to_string())?;
    let conn = rusqlite::Connection::open(home.store()).map_err(|e| e.to_string())?;
    let events: i64 = conn
        .query_row("SELECT count(*) FROM events", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let log = store.log(node.device_writer()).map_err(|e| e.to_string())?;
    let refusals = log
        .into_iter()
        .filter(|s| s.link.header.kind == EventKind::SegmentRefusal)
        .collect();
    Ok((refusals, events as usize))
}

#[when(regex = r#"^the person runs "parinn verify" twice$"#)]
fn verify_twice(w: &mut World) -> Result<(), String> {
    for _ in 0..2 {
        run_core(w, &["verify"], None)?;
        let out = last_run(w)?;
        let (code, stderr) = (
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        );
        let (refusals, events) = refusal_events(w)?;
        steps(w).runs.push((code, stderr, refusals.len(), events));
    }
    Ok(())
}

#[then(regex = r"^every segment this node wrote carries a format version$")]
fn versions_carried(w: &mut World) -> Result<(), String> {
    let conn = rusqlite::Connection::open(home(w)?.store()).map_err(|e| e.to_string())?;
    let (all, supported, refused): (i64, i64, i64) = conn
        .query_row(
            "SELECT count(*), count(*) FILTER (WHERE format_version = ?1),
             count(*) FILTER (WHERE format_version = 99) FROM segments",
            [store::SEGMENT_VERSION],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?;
    // Every segment but the one the fixture marked carries the version
    // this node writes.
    if refused == 1 && supported == all - 1 && supported > 0 {
        return Ok(());
    }
    Err(format!(
        "of {all} segments, {supported} are of the written version and {refused} of 99"
    ))
}

#[then(regex = r"^the supported segment is read$")]
fn supported_read(w: &mut World) -> Result<(), String> {
    let (_, events) = refusal_events(w)?;
    // Every event but the refused segment's one.
    let read = format!(
        "the chains of the {} events in supported segments hold",
        events - 1
    );
    match steps(w).runs.last() {
        Some((_, stderr, _, _)) if stderr.contains(&read) => Ok(()),
        run => Err(format!("parinn verify did not read {read:?}: {run:?}")),
    }
}

#[then(
    regex = r"^the version 99 segment is refused each time, and an audit entry records each refusal with its unsupported format version$"
)]
fn refused_each_time(w: &mut World) -> Result<(), String> {
    let runs = steps(w).runs.clone();
    let refused = |(code, stderr, _, _): &(Option<i32>, String, usize, usize)| {
        *code == Some(3) && stderr.contains("format version 99, which this parinn does not support")
    };
    if runs.len() != 2 || !runs.iter().all(refused) {
        return Err(format!("parinn verify did not refuse each time: {runs:?}"));
    }
    let audit = Log::new(home(w)?.audit())
        .entries()
        .map_err(|e| e.to_string())?;
    let entries: Vec<_> = audit
        .iter()
        .filter(|e| e.counter.as_deref() == Some("segment_refused"))
        .collect();
    if entries.len() == 2 && entries.iter().all(|e| e.detail.contains(":format-99")) {
        return Ok(());
    }
    Err(format!("the audit log holds {entries:?}"))
}

#[then(
    regex = r#"^exactly one structural event in this node's device seat in its personal room records the refusal, appended when the segment was first refused, carrying only the writer id, the refused seq range, the segment's digest and the typed reason "unsupported format version", never the segment's content or free text$"#
)]
fn recorded_once(w: &mut World) -> Result<(), String> {
    let writer = steps(w)
        .refused
        .ok_or("no step made the writer")?
        .to_string();
    let first_run = steps(w).runs.first().map(|r| r.2);
    let (refusals, _) = refusal_events(w)?;
    let [refusal] = refusals.as_slice() else {
        return Err(format!("{} refusal events", refusals.len()));
    };
    let content = refusal
        .content
        .clone()
        .ok_or("the refusal holds no content")?;
    let digest = content["digest"].as_str().unwrap_or_default();
    let expected = json!({
        "writer": writer,
        "first": 2,
        "last": 2,
        "digest": digest,
        "reason": "unsupported format version",
    });
    if first_run == Some(1)
        && refusal.link.header.provenance == Provenance::Structural
        && RecordDigest::from_text(digest).is_ok()
        && content == expected
    {
        return Ok(());
    }
    Err(format!(
        "the refusal event holds {content}, {first_run:?} after the first run"
    ))
}

#[then(
    regex = r"^the second refusal of that writer for that reason is counted and audited, and appends no event$"
)]
fn second_appends_nothing(w: &mut World) -> Result<(), String> {
    let runs = steps(w).runs.clone();
    let audited = crate::record_search::audited(w, "segment_refused")?;
    match runs.as_slice() {
        [first, second] if first.3 == second.3 && second.2 == 1 && audited == 2 => Ok(()),
        _ => Err(format!("{audited} entries after {runs:?}")),
    }
}

#[then(regex = r"^the rebuild only reads the recorded refusal and appends no event$")]
fn rebuild_appends_nothing(w: &mut World) -> Result<(), String> {
    let out = last_run(w)?;
    if !out.status.success() {
        return Err(format!(
            "parinn rebuild failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let before = steps(w).runs.last().map(|r| r.3);
    let (refusals, events) = refusal_events(w)?;
    if refusals.len() == 1 && before == Some(events) {
        return Ok(());
    }
    Err(format!(
        "{events} events and {} refusals after the rebuild",
        refusals.len()
    ))
}

#[then(regex = r"^the version 99 segment file is byte-identical to before$")]
fn refused_unchanged(w: &mut World) -> Result<(), String> {
    let now = refused_rows(w)?;
    if !now.is_empty() && now == steps(w).refused_rows {
        return Ok(());
    }
    Err(format!("the refused segment changed: {now:?}"))
}
