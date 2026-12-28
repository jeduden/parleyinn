//! The steps of SRS §5.10, observability (OPS). `@OPS-02`, `@OPS-03`
//! and `@OPS-05` are bound here, `@OPS-07` in `observability_acts`: the audit log's chain across a rotation,
//! `parinn doctor` failing while a counter rose since the counters were
//! last acknowledged or the recovery key does not match, and where the structured log's lines go. A hook a
//! step runs is the built core's `parinn hook`, confined, with the hook
//! input on its stdin.

use std::fs;
use std::io::Write as _;
use std::path::PathBuf;

use ::record::canonical;
use ::record::digest::Digest;
use audit::entry::{Counter, Entry, Kind, Occurrence};
use audit::log::{Log, ROTATE_AT};
use cucumber::{given, then, when};
use serde_json::Value;

use crate::World;
use crate::administration::configure;
use crate::pins::{pinned, succeeds};
use crate::record::{
    HOOK_BUDGET, first_start, home, last_run, person_command, run_core, run_core_at_terminal,
    set_env,
};
use crate::record_hooks::{session_path, session_start};
use crate::record_transcript::{ingest, remember_counters};
use crate::restore::restore_block_of;
use crate::security_redaction::{append, transcript};

/// A recorded Claude Code 2.1.296 `SessionStart` hook input.
const SESSION_START: &str = "testdata/claude-code/2.1.296/hooks/clear/01-SessionStart.json";

/// A hook input cut off inside its first member: no JSON object.
const MALFORMED: &str = "{\"session_id\": ";

/// What a filled audit file's entries report.
const FILLER: Occurrence = Occurrence::Degraded {
    kind: Kind::Rejected,
    counter: Counter::HookRejected,
    operation: "hook UserPromptSubmit",
    detail: "not a JSON object",
};

#[given(regex = r"^an audit log that has reached its rotation size$")]
fn audit_log_at_rotation_size(w: &mut World) -> Result<(), String> {
    let home = first_start(w)?;
    let log = Log::new(home.audit());
    let mut last = log.append(&FILLER, 0).map_err(|e| e.to_string())?;
    let path = log.file(1);
    let mut text = String::new();
    let mut size = fs::metadata(&path).map_err(|e| e.to_string())?.len();
    while size < ROTATE_AT {
        let e = Entry::next(&FILLER, last.number + 1, 0, last.hash).map_err(|e| e.to_string())?;
        let line = format!("{}\n", e.line().map_err(|e| e.to_string())?);
        size += line.len() as u64;
        text.push_str(&line);
        last = e;
    }
    fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(|e| e.to_string())?;
    if log.file(2).exists() {
        return Err("the audit log has rotated already".to_owned());
    }
    Ok(())
}

/// The audit file at `name`, relative to the home.
fn audit_file(w: &World, name: &str) -> Result<PathBuf, String> {
    Ok(home(w)?.root().join(name))
}

/// Each line of the file at `path`.
fn lines(path: &PathBuf) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(text.lines().map(str::to_owned).collect())
}

#[then(regex = r#"^the file "(audit/[^"]+)" is created with mode (0[0-7]{3})$"#)]
fn created_with_mode(w: &mut World, name: String, mode: String) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let path = audit_file(w, &name)?;
    let meta = fs::metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let found = meta.permissions().mode() & 0o777;
    if format!("{found:04o}") == mode {
        return Ok(());
    }
    Err(format!("{name} has mode {found:04o}, not {mode}"))
}

#[then(
    regex = r#"^its first entry's previous hash equals the hash of the last entry in "(audit/[^"]+)"$"#
)]
fn first_chains_to_last(w: &mut World, before: String) -> Result<(), String> {
    let next = audit_file(w, "audit/audit-000002.jsonl")?;
    let first = lines(&next)?
        .into_iter()
        .next()
        .ok_or("the new audit file holds no entry")?;
    let last = lines(&audit_file(w, &before)?)?
        .pop()
        .ok_or("the full audit file holds no entry")?;
    let (first, last) = (
        Entry::parse(&first).map_err(str::to_owned)?,
        Entry::parse(&last).map_err(str::to_owned)?,
    );
    if first.prev_hash == last.hash && first.number == last.number + 1 {
        return Ok(());
    }
    Err(format!(
        "entry {} does not chain to entry {}, the last in {before}",
        first.number, last.number
    ))
}

#[then(
    regex = r#"^every entry is RFC 8785 canonical JSON whose SHA-256 chain verifies with "parinn verify"$"#
)]
fn every_entry_canonical_and_chained(w: &mut World) -> Result<(), String> {
    let log = Log::new(home(w)?.audit());
    let mut prev = Digest::ZERO;
    let mut count = 0_u64;
    for n in 1.. {
        let path = log.file(n);
        if !path.exists() {
            break;
        }
        for line in lines(&path)? {
            let mut value: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
            if canonical::encode(&value).map_err(|e| e.to_string())? != line {
                return Err(format!(
                    "an entry of {} is not canonical JSON",
                    path.display()
                ));
            }
            let hash = value
                .as_object_mut()
                .and_then(|o| o.remove("hash"))
                .and_then(|h| h.as_str().map(str::to_owned))
                .ok_or("an entry has no hash")?;
            if value["prev_hash"].as_str() != Some(prev.to_hex().as_str()) {
                return Err(format!(
                    "entry {} does not chain to the one before",
                    value["entry"]
                ));
            }
            let body = canonical::encode(&value).map_err(|e| e.to_string())?;
            let want = Digest::of(&[body.as_bytes()]);
            if want.to_hex() != hash {
                return Err(format!(
                    "entry {}'s hash is not SHA-256 over the rest",
                    value["entry"]
                ));
            }
            prev = want;
            count += 1;
        }
    }
    run_core(w, &["verify", "--json"], None)?;
    let out = last_run(w)?;
    if !out.status.success() {
        return Err(format!(
            "parinn verify exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let report: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    if report["audit"]["entries"] == serde_json::json!(count) && count > 1 {
        return Ok(());
    }
    Err(format!(
        "parinn verify checked {} audit entries, not the {count} the log holds",
        report["audit"]["entries"]
    ))
}

#[then(regex = r#"^it names "(audit-[^"]+)" as ending in an unfinished entry$"#)]
fn names_unfinished(w: &mut World, name: String) -> Result<(), String> {
    let said = String::from_utf8_lossy(&last_run(w)?.stderr).into_owned();
    if said.contains(&format!("ends in an unfinished entry in {name};")) {
        return Ok(());
    }
    Err(format!("doctor says {said:?}"))
}

/// What the scenario's audit file held once an append to it was cut
/// short, and how much of it was whole.
#[derive(Default)]
struct CutShort {
    held: Vec<u8>,
    whole: usize,
}

#[when(regex = r#"^an append to "(audit/[^"]+)" is cut short$"#)]
fn append_cut_short(w: &mut World, name: String) -> Result<(), String> {
    let path = audit_file(w, &name)?;
    let mut held = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let whole = held.len();
    let last = lines(&path)?.pop().ok_or("the audit file holds no entry")?;
    let last = Entry::parse(&last).map_err(str::to_owned)?;
    let next = Entry::next(&FILLER, last.number + 1, last.time, last.hash)
        .and_then(|e| e.line())
        .map_err(|e| e.to_string())?;
    held.extend(&next.as_bytes()[..next.len() / 2]);
    fs::write(&path, &held).map_err(|e| e.to_string())?;
    *w.section::<CutShort>() = CutShort { held, whole };

    Ok(())
}

#[then(
    regex = r#"^its first entry notes the length and SHA-256 of the unfinished entry in "(audit/[^"]+)", whose bytes have not changed$"#
)]
fn first_notes_unfinished(w: &mut World, cut: String) -> Result<(), String> {
    let now = fs::read(audit_file(w, &cut)?).map_err(|e| e.to_string())?;
    let first = lines(&audit_file(w, "audit/audit-000003.jsonl")?)?
        .into_iter()
        .next()
        .ok_or("the new audit file holds no entry")?;
    let first = Entry::parse(&first).map_err(str::to_owned)?;
    let was = w.section::<CutShort>();
    if now != was.held {
        return Err(format!("{cut} changed"));
    }
    let unfinished = &was.held[was.whole..];
    let (length, hash) = (unfinished.len(), Digest::of(&[unfinished]).to_hex());
    let named = ["audit-000002.jsonl", &format!(" {length} bytes"), &hash]
        .iter()
        .all(|part| first.detail.contains(part));
    if named && first.counter.as_deref() == Some("audit_entry_unfinished") {
        return Ok(());
    }
    Err(format!(
        "the first entry says {:?}, not {length} bytes with SHA-256 {hash}",
        first.detail
    ))
}

#[when(regex = r#"^a byte of the unfinished entry in "(audit/[^"]+)" is changed$"#)]
fn unfinished_changed(w: &mut World, name: String) -> Result<(), String> {
    let path = audit_file(w, &name)?;
    let was = w.section::<CutShort>();
    was.held[was.whole] ^= 1;

    fs::write(&path, &was.held).map_err(|e| e.to_string())
}

#[given(
    regex = r#"^the person has acknowledged the counters at a terminal with "parinn counter ack", a neutral principal act$"#
)]
fn acknowledged(w: &mut World) -> Result<(), String> {
    run_core_at_terminal(w, &["counter", "ack"])?;
    let out = last_run(w)?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "parinn counter ack exited {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout).trim()
    ))
}

#[when(
    regex = r"^the recovery key's entry in the key store (holds another node's recovery key|is emptied|cannot be read)$"
)]
fn recovery_key_entry(w: &mut World, holds: String) -> Result<(), String> {
    let (keys, entry) = (home(w)?.key_store(), key::key_store::Entry::recovery());
    keys.remove(&entry).map_err(|e| e.to_string())?;
    match holds.as_str() {
        "is emptied" => return Ok(()),
        // An owner-only directory where the entry's file belongs: a
        // read of it fails.
        "cannot be read" => {
            let file = home(w)?.keys().join(format!("{}.key", entry.name()));
            let mut dir = fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
            return dir.create(file).map_err(|e| e.to_string());
        }
        _ => {}
    }

    key::recovery_key::RecoveryKey::mint(&mut key::random::OsEntropy)
        .and_then(|other| other.keep(keys.as_ref(), &entry))
        .map_err(|e| e.to_string())
}

#[then(regex = r#"^"parinn status" shows the recovery key as "([a-z]+)"$"#)]
fn status_shows_recovery_key(w: &mut World, state: String) -> Result<(), String> {
    person_command(w, "status --json")?;
    let out = last_run(w)?;
    let status: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let shown = &status["keys"]["recovery_key"];
    if *shown == state.as_str() {
        return Ok(());
    }
    Err(format!(
        "status shows the recovery key as {shown}, not {state}"
    ))
}

#[when(regex = r#"^the hook "([A-Za-z]+)" runs with (a malformed JSON object|a valid input)$"#)]
fn hook_runs(w: &mut World, hook: String, input: String) -> Result<(), String> {
    let input = if input == "a valid input" {
        let path = testkit::repo_root().join(SESSION_START);
        fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?
    } else {
        MALFORMED.as_bytes().to_vec()
    };
    remember_counters(w)?;
    run_core(w, &["hook", &hook], Some(&input))
}

/// The hook budget of `SessionStart`, as NFR-02 fixes it.
const SESSION_START_BUDGET_MS: u64 = 150;

#[when(regex = r#"^the hook "SessionStart" runs past its (\d+) ms hook budget$"#)]
fn hook_runs_past_budget(w: &mut World, budget: u64) -> Result<(), String> {
    if budget != SESSION_START_BUDGET_MS {
        return Err(format!(
            "the SessionStart hook budget is {SESSION_START_BUDGET_MS} ms, not {budget} ms"
        ));
    }
    remember_counters(w)?;
    // The development build's seam sets a budget no handler can keep.
    set_env(w, HOOK_BUDGET, "0");
    let input = session_start(w, "ops-run", "startup")?;
    run_core(
        w,
        &["hook", "SessionStart"],
        Some(input.to_string().as_bytes()),
    )
}

#[when(regex = r#"^the hook "SessionStart" runs with an unreadable transcript path$"#)]
fn hook_runs_unreadable(w: &mut World) -> Result<(), String> {
    remember_counters(w)?;
    // A path below a file is no directory entry the handler can look at.
    let file = session_path(w, "ops-file")?;
    fs::write(&file, "").map_err(|e| e.to_string())?;
    let mut input = session_start(w, "ops-run", "startup")?;
    input["transcript_path"] = serde_json::json!(file.join("below.jsonl"));
    run_core(
        w,
        &["hook", "SessionStart"],
        Some(input.to_string().as_bytes()),
    )
}

/// The least pin budget the settings key takes holds neither pin, so one
/// restore block omits both.
#[when(
    regex = r#"^the hook "SessionStart" runs with source "compact" and 2 pins over the pin budget$"#
)]
fn hook_runs_over_the_pin_budget(w: &mut World) -> Result<(), String> {
    for text in ["Never push directly to main.", "Use the staging database."] {
        pinned(w, text)?;
    }
    configure(w, "[pin_budget]\nmax_model_tokens = 1\n")?;
    succeeds(w, &["configuration", "accept"])?;
    remember_counters(w)?;
    restore_block_of(w, "compact").map(drop)
}

#[then(
    regex = r#"^the entry that feeds "([a-z_]+)" names its operation and cause and stands for (\d+) like cases, all of the second it gives$"#
)]
fn entry_stands_for(w: &mut World, counter: String, cases: u64) -> Result<(), String> {
    let entries = Log::new(home(w)?.audit())
        .entries()
        .map_err(|e| e.to_string())?;
    let feeding: Vec<&Entry> = entries
        .iter()
        .filter(|e| e.counter.as_deref() == Some(counter.as_str()))
        .collect();
    let [entry] = feeding[..] else {
        return Err(format!("{} entries feed {counter}, not 1", feeding.len()));
    };
    if entry.operation.is_empty() || entry.detail.is_empty() {
        return Err(format!(
            "the entry names no operation or no cause: {entry:?}"
        ));
    }
    // The cases happened while this scenario ran.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let of_this_run = entry.time <= now && now - entry.time <= 300;
    if entry.cases.unwrap_or(1) == cases && of_this_run {
        return Ok(());
    }
    Err(format!(
        "the entry does not stand for {cases} cases: {entry:?}"
    ))
}

/// An AWS access key, as AWS documents an example one.
const AWS_SECRET: &str = "AKIAIOSFODNN7EXAMPLE";

#[when(regex = r"^the transcript contains an AWS secret key and is ingested$")]
fn ingests_a_secret(w: &mut World) -> Result<(), String> {
    let line = serde_json::json!({
        "type": "attachment",
        "attachment": {"type": "note", "text": format!("key {AWS_SECRET}")},
    });
    append(w, "run-a", &line)?;
    let path = transcript(w, "run-a")?;
    ingest(w, &path)
}

/// Where `logging is configured to` sends the structured log.
#[derive(Debug, Default)]
struct LogDestination {
    stderr: bool,
}

/// The home's log file.
fn log_file(w: &World) -> Result<PathBuf, String> {
    Ok(home(w)?.root().join("logs").join("parinn.jsonl"))
}

#[given(regex = r#"^logging is configured to (the file "logs/parinn\.jsonl"|stderr)$"#)]
fn logging_configured(w: &mut World, target: String) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;

    let stderr = target == "stderr";
    w.section::<LogDestination>().stderr = stderr;
    let home = first_start(w)?;
    let setting = if stderr { "stderr" } else { "file" };
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(home.root().join("config.toml"))
        .and_then(|mut f| writeln!(f, "structured_log.destination = \"{setting}\""))
        .map_err(|e| e.to_string())?;
    // A transcript for `parinn ingest --all` to log.
    let transcript = session_path(w, "ops-log")?;
    fs::write(transcript, "{\"type\":\"user\"}\n").map_err(|e| e.to_string())
}

/// Fails unless `line` is a JSON object with "time", "level" and "msg".
fn log_object(line: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(line).map_err(|e| format!("{line}: {e}"))?;
    if value["time"].is_u64() && value["level"].is_string() && value["msg"].is_string() {
        return Ok(value);
    }
    Err(format!(
        r#"no object with "time", "level" and "msg": {line}"#
    ))
}

#[then(
    regex = r#"^every line written to (?:the file "logs/parinn\.jsonl"|stderr) is a JSON object with "time", "level" and "msg"$"#
)]
fn every_line_is_an_object(w: &mut World) -> Result<(), String> {
    let stderr = w.section::<LogDestination>().stderr;
    let file = log_file(w)?;
    let out = last_run(w)?;
    if !out.status.success() {
        return Err(format!("parinn ingest exited {}", out.status));
    }
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    // Nowhere else: the other of the two holds nothing.
    let written = if stderr {
        if file.exists() {
            return Err(format!("{} was written too", file.display()));
        }
        said.lines().map(str::to_owned).collect()
    } else {
        if !said.is_empty() {
            return Err(format!("stderr was written too: {said}"));
        }
        lines(&file)?
    };
    for line in &written {
        log_object(line)?;
    }
    if written.iter().any(|l| l.contains("\"ingested\"")) {
        return Ok(());
    }
    Err(format!("no line says ingested among {written:?}"))
}

#[then(regex = r"^the process opened no network connection$")]
fn no_connection(w: &mut World) -> Result<(), String> {
    // `run_core` starts the core confined to no network and fails the
    // step on any socket it, or anything it starts, tries to open.
    last_run(w).map(|_| ())
}

#[then(regex = r"^the hook handler writes nothing to stderr and opens no network connection$")]
fn hook_is_silent(w: &mut World) -> Result<(), String> {
    let out = last_run(w)?;
    if out.status.success() && out.stderr.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the hook handler exited {} saying {:?}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    ))
}

#[then(
    regex = r#"^the home's log file records the failure as a JSON object with "time", "level" and "msg"$"#
)]
fn failure_is_logged(w: &mut World) -> Result<(), String> {
    let written = lines(&log_file(w)?)?;
    let objects = written
        .iter()
        .map(|l| log_object(l))
        .collect::<Result<Vec<_>, _>>()?;
    let recorded = objects.iter().any(|o| {
        o["msg"] == "hook failed"
            && o["fields"]["operation"] == "hook SessionStart"
            && o["fields"]["detail"] == "transcript path could not be read"
    });
    if recorded {
        return Ok(());
    }
    Err(format!(
        "no line records the hook's failure among {written:?}"
    ))
}
