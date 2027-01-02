//! The steps of SEC-12 and REC-17 that phase 14 of plan 2609292012
//! carries: the selectors `parinn quarantine` takes, and the second half of
//! the erasure steps, moved from `erasure.rs` to keep each file in its
//! limit; and, by phase 17 of plan 2609292013, the class of a quarantine
//! that removes a pin from a restore block (SEC-12).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use ::record::chain;
use ::record::commitment::commit;
use ::record::event::{EventKind, Provenance};
use ::record::id::{Address, WriterId};
use ::record::range::Range;
use administration::act::{OpenRisks, open_residual_risks};
use cucumber::{given, then};
use serde_json::{Value, json};

use crate::World;
use crate::pins::{edit_pin, pinned, succeeds};
use crate::record::{home, last_run, run_core, run_core_at_terminal};
use crate::record_search::{audited, call_tool};
use crate::record_transcript::ingest;
use crate::restore::{expected, restore_block_of};
use crate::security_redaction::{found_in_home, name_transcript};

use crate::erasure::*;

/// The lines of the run `name`: three web pages the agent fetched, then
/// small lines up to `count`, those up to `early` stamped before 2026 and
/// the rest `stamp`. Small lines keep the cap's pages few.
fn run_lines(name: &str, count: u64, early: u64, stamp: &str) -> Result<Vec<Value>, String> {
    let mut lines = Vec::new();
    for n in 1..=3 {
        let mut pair = crate::recall::pair(n, &format!("{name} page {n}"))?;
        pair[0]["message"]["content"][0]["name"] = json!("WebFetch");
        lines.extend(pair);
    }
    let first = if name == "r-1" { "1" } else { "2" };
    for (i, line) in lines.iter_mut().enumerate() {
        // Lines of two runs never share a `uuid`.
        let uuid = line["uuid"].as_str().unwrap_or_default().to_owned();
        line["uuid"] = json!(format!("{first}{}", &uuid[1..]));
        line["sessionId"] = json!(name);
        line["timestamp"] = json!(if (i as u64) < early {
            "2025-12-15T10:00:00Z"
        } else {
            stamp
        });
    }
    for seq in lines.len() as u64 + 1..=count {
        let at = if seq <= early {
            "2025-12-15T10:00:00Z"
        } else {
            stamp
        };
        // A turn near the end closes the span that holds the calls.
        lines.push(if seq + 2 == count {
            json!({"type": "user", "promptSource": "sdk", "timestamp": at, "sessionId": name,
                "uuid": format!("{first}0000000-0000-4000-8000-00000000ffff"),
                "message": {"role": "user", "content": "go on"}})
        } else {
            json!({"type": "queue-operation", "operation": "dequeue",
                "timestamp": at, "sessionId": name})
        });
    }

    Ok(lines)
}

/// Makes the run `name`, ingests it and names its transcript.
fn make_and_ingest(w: &mut World, name: &str, lines: &[Value]) -> Result<(), String> {
    let dir = w.home.join(".claude").join("projects").join("-w-app");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path: PathBuf = dir.join(format!("{name}.jsonl"));
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(&path, text).map_err(|e| e.to_string())?;
    name_transcript(w, name, path.clone());
    ingest(w, &path)
}

#[given(regex = r"^a store whose events match the quarantine selector (.+)$")]
fn store_matching(w: &mut World, selector: String) -> Result<(), String> {
    if selector.starts_with("--flag") {
        return Err(
            "no event carries a flag before PRV-07 (M5), so no store holds an event this selector matches"
                .to_owned(),
        );
    }
    // Run r-1 has 130 lines, those up to 60 stamped in 2025; run r-2
    // has 10, stamped in 2026.
    make_and_ingest(
        w,
        "r-1",
        &run_lines("r-1", 130, 60, "2026-02-15T10:00:00Z")?,
    )?;
    make_and_ingest(w, "r-2", &run_lines("r-2", 10, 0, "2026-03-01T10:00:00Z")?)?;
    crate::recall::record_runs(w)?;
    let store = open(w)?;
    let runs = store.ingested_runs().map_err(|e| e.to_string())?;
    let first = runs
        .iter()
        .find(|r| r.harness_session == "r-1")
        .ok_or("run r-1 was not recorded")?;
    let seat = store
        .seat(first.writer)
        .map_err(|e| e.to_string())?
        .ok_or("run r-1 has no seat")?;
    let steps = er(w);
    steps.selector = Some(selector);
    steps.placeholders = vec![
        ("s-1".to_owned(), seat.seat.to_string()),
        ("room-1".to_owned(), seat.room.to_string()),
        ("w-1".to_owned(), first.writer.to_string()),
    ];
    // The first run seat a node starts is `A1`.
    drop(store);
    if writer_labelled(w, "A1").ok() != Some(first.writer) {
        // Labels are assigned when an address is first asked for.
        run_core(w, &["event", "expand", "A1:1"], None)?;
    }

    Ok(())
}

/// The writer holding `label`, when one is assigned.
fn writer_labelled(w: &World, label: &str) -> Result<WriterId, String> {
    writer_of(w, label)
}

#[derive(Debug, Clone)]
struct Event {
    writer: WriterId,
    seq: u64,
    provenance: Provenance,
    stamp: Option<String>,
    /// The tools it calls.
    calls: Vec<String>,
}

/// Every event of the two runs, with what a selector reads of it.
fn events(w: &World) -> Result<(Vec<Event>, WriterId), String> {
    let store = open(w)?;
    let mut out = Vec::new();
    let mut first = None;
    for run in store.ingested_runs().map_err(|e| e.to_string())? {
        if run.harness_session == "r-1" {
            first = Some(run.writer);
        }
        for stored in store.log(run.writer).map_err(|e| e.to_string())? {
            out.push(Event {
                writer: run.writer,
                seq: stored.link.header.address.seq.get(),
                provenance: stored.link.header.provenance.clone(),
                stamp: stored.transcript_timestamp,
                calls: called(&stored.content.unwrap_or_default())?,
            });
        }
    }

    Ok((out, first.ok_or("run r-1 was not recorded")?))
}

/// The tools the transcript line an event holds as `content` calls.
fn called(content: &Value) -> Result<Vec<String>, String> {
    let Some(text) = content["text"].as_str() else {
        return Ok(Vec::new());
    };
    let line: Value = serde_json::from_str(text).map_err(|e| format!("{text:?}: {e}"))?;
    let parts = line["message"]["content"].as_array();

    Ok(parts
        .into_iter()
        .flatten()
        .filter(|part| part["type"] == "tool_use")
        .filter_map(|part| part["name"].as_str().map(str::to_owned))
        .collect())
}

/// Whether the quarantine `selector` holds `event`, as the scenario
/// reads its words, `first` being the writer of run r-1.
fn selected(selector: &str, event: &Event, first: WriterId) -> Result<bool, String> {
    let mut parts = selector.split_whitespace();
    let (flag, value) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    Ok(match flag {
        "--range" => {
            let range = Range::parse(value).map_err(|e| e.to_string())?;
            event.writer == first && range.from.get() <= event.seq && event.seq <= range.to.get()
        }
        "--run" | "--author" | "--writer" => event.writer == first,
        // Both runs lie in the personal room.
        "--room" => true,
        "--provenance" => event.provenance.name() == value,
        "--since" => event.stamp.as_deref().is_some_and(|s| s >= value),
        other => return Err(format!("no step knows the selector {other:?}")),
    })
}

/// The arguments a selector is added with: the scenario's words, the
/// ids they stand for put in.
fn added_args(w: &mut World, selector: &str) -> Vec<String> {
    words(selector)
        .into_iter()
        .map(|a| {
            er(w)
                .placeholders
                .iter()
                .find(|(shown, _)| *shown == a)
                .map_or(a, |(_, real)| real.clone())
        })
        .collect()
}

/// The last principal act of `name` the device seat recorded.
fn last_act(w: &World, name: &str) -> Result<(Provenance, Value), String> {
    let store = open(w)?;
    let node = administration::node::Node::find(&home(w)?, &store).map_err(|e| e.to_string())?;
    store
        .log(node.device_writer())
        .map_err(|e| e.to_string())?
        .into_iter()
        .rev()
        .filter(|s| s.link.header.kind == EventKind::PrincipalAct)
        .find_map(|s| {
            let content = s.content?;
            (content["act"] == name).then_some((s.link.header.provenance, content))
        })
        .ok_or_else(|| format!("the device seat recorded no {name} act"))
}

#[then(regex = r#"^an "operator" event records the quarantine with the reason "([^"]+)"$"#)]
fn operator_event_records(w: &mut World, reason: String) -> Result<(), String> {
    let out = last_run(w)?;
    if !out.status.success() {
        return Err(format!(
            "parinn quarantine add exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let (provenance, act) = last_act(w, "quarantine_add")?;
    if provenance != Provenance::Operator {
        return Err(format!("the quarantine is a {} event", provenance.name()));
    }
    if act["reason"] != reason {
        return Err(format!(
            "the quarantine states the reason {}",
            act["reason"]
        ));
    }
    let selector = er(w).selector.clone().unwrap_or_default();
    let kind = selector
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_start_matches("--");
    let recorded = act["selector"]["by"].as_str().unwrap_or_default();
    let want = match kind {
        "author" | "since" | "run" | "room" | "writer" | "range" | "provenance" | "flag" => kind,
        other => return Err(format!("no step knows the selector {other:?}")),
    };
    if recorded != want {
        return Err(format!(
            "the quarantine records the selector {recorded:?}, wanting {want:?}"
        ));
    }
    er(w).added = added_args(w, &selector);

    Ok(())
}

#[then(
    regex = r"^the matched events are absent from every later recall, landmark, injection and trusted-only export on this node$"
)]
fn matched_absent(w: &mut World) -> Result<(), String> {
    marker_is_not_a_tombstone()?;
    let selector = er(w).selector.clone().ok_or("no step chose a selector")?;
    let (events, first) = events(w)?;
    let writers: BTreeSet<WriterId> = events.iter().map(|e| e.writer).collect();
    let mut calls = BTreeMap::new();
    for writer in writers {
        let seen = recall_all(w, writer)?;
        for event in events.iter().filter(|e| e.writer == writer) {
            let held = selected(&selector, event, first)?;
            for tool in event.calls.iter().filter(|_| !held) {
                *calls.entry(tool.clone()).or_default() += 1;
            }
            let shown = seen.items.contains(&event.seq);
            if held && (shown || !seen.quarantined(event.seq)) {
                return Err(format!(
                    "{}:{} matches {selector:?} yet is {}",
                    event.writer,
                    event.seq,
                    if shown {
                        "recalled"
                    } else {
                        "not marked quarantined"
                    }
                ));
            }
            if !held && !shown {
                return Err(format!(
                    "{}:{} matches no quarantine yet is held back",
                    event.writer, event.seq
                ));
            }
        }
    }
    restore_block_holds(w, &[])?;
    // No trusted-only export is built yet, so none can carry an event.
    landmarks_name(w, &calls)
}

/// Fails unless the landmarks count the `calls` of each tool no quarantine
/// holds, and no other: a quarantined one names no tool (LMK-04).
fn landmarks_name(w: &mut World, calls: &BTreeMap<String, u64>) -> Result<(), String> {
    let landmarks = call_tool(w, "landmark_list", json!({}))?;
    let envelope: Value = serde_json::from_str(&landmarks.text)
        .map_err(|e| format!("landmark_list answered {:?}: {e}", landmarks.text))?;
    let listed = envelope["structural"]["landmarks"].as_array();
    let mut named = BTreeMap::new();
    for (tool, n) in listed
        .ok_or("landmark_list answered no landmarks")?
        .iter()
        .flat_map(|l| l["tools"].as_object().into_iter().flatten())
    {
        *named.entry(tool.clone()).or_default() += n.as_u64().unwrap_or_default();
    }
    if named == *calls {
        return Ok(());
    }

    Err(format!(
        "the landmarks name the tool calls {named:?}, wanting {calls:?}: {envelope}"
    ))
}

/// The pin the scenario's person adds once its quarantine is recorded, and
/// the text they edit it to.
const PIN: &str = "Never push directly to main; open a pull request.";
const EDITED: &str = "Never push directly to main; open a pull request and wait for review.";

/// Fails unless the restore block after a compaction is the text
/// ParleyInn ships around `pins`, byte for byte.
fn restore_block_holds(w: &mut World, pins: &[&str]) -> Result<(), String> {
    let (block, wanted) = (restore_block_of(w, "compact")?, expected(w, pins)?);
    if block == wanted {
        return Ok(());
    }

    Err(format!("the restore block is {block:?}, not {wanted:?}"))
}

/// Fails if a restore block holds a landmark, by its address range or by
/// writer and seqs: none enters one before INJ-01, which must then prove
/// here that a cut quarantine leaves it in.
fn no_landmark_restored(w: &mut World) -> Result<(), String> {
    let listed = call_tool(w, "landmark_list", json!({}))?;
    let listed: Value = serde_json::from_str(&listed.text).map_err(|e| e.to_string())?;
    let ranges: Vec<String> = listed["structural"]["landmarks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l["address_range"].as_str().map(str::to_owned))
        .collect();
    if ranges.is_empty() {
        return Err(format!("no landmark to look for: {listed}"));
    }
    let block = restore_block_of(w, "compact")?;
    let held = ranges.iter().find(|range| {
        let writer = range.rsplit('/').nth(1).unwrap_or(range);
        block.contains(writer) || block.contains("landmark")
    });

    held.map_or(Ok(()), |range| {
        Err(format!(
            "the restore block holds the landmark {range}: {block:?}"
        ))
    })
}

/// Fails unless the last quarantine recorded is an act of `class`.
fn last_quarantine_is(w: &World, class: &str) -> Result<(), String> {
    let (_, act) = last_act(w, "quarantine_add")?;
    if act["class"] == class {
        return Ok(());
    }

    Err(format!(
        "the quarantine of {} is a {} act, not a {class} one",
        act["selector"], act["class"]
    ))
}

#[then(
    regex = r"^a quarantine that would remove a pin, a pin version or a landmark from a restore block takes effect only as a confirmed widening principal act$"
)]
fn removes_a_pin_only_as_a_widening_act(w: &mut World) -> Result<(), String> {
    // What the scenario quarantined was in no restore block.
    last_quarantine_is(w, "cut")?;
    no_landmark_restored(w)?;

    let pin = pinned(w, PIN)?;
    let second = edit_pin(w, &pin, EDITED)?;
    let add = ["quarantine", "add", "--range", &second];
    refused_while_risks_are_open(w, &add)?;
    // The quarantine by room covers this pin too but, a cut act, leaves a
    // version recorded after it in the restore block.
    restore_block_holds(w, &[EDITED])?;

    accept_risks(w)?;
    succeeds(w, &add)?;
    last_quarantine_is(w, "widening")?;
    restore_block_holds(w, &[PIN])
}

#[then(
    regex = r"^a pin version or landmark recorded after a cut quarantine, in whichever room, leaves a restore block only through a widening one$"
)]
fn leaves_after_a_cut_only_through_a_widening_one(w: &mut World) -> Result<(), String> {
    // The step before proves it of the personal room's pins.
    no_landmark_restored(w)?;
    let (room, first) = pinned_in_a_room(w, "release")?;
    let (add, first) = (["quarantine", "add", "--room", &room], first.as_str());
    succeeds(w, &["quarantine", "add", "--range", first])?;
    restores_by(w, first, None)?;

    // Nothing of the room restores now, so one of the room is a cut act.
    succeeds(w, &add)?;
    last_quarantine_is(w, "cut")?;
    succeeds(w, &["pin", "edit", first, EDITED])?;
    restores_by(w, first, Some(2))?;

    succeeds(w, &add)?;
    last_quarantine_is(w, "widening")?;
    restores_by(w, first, None)
}

/// Creates the room `name` with the pin [`PIN`], and gives its id and that
/// pin's address.
fn pinned_in_a_room(w: &mut World, name: &str) -> Result<(String, String), String> {
    let room = succeeds(w, &["room", "create", name])?.trim().to_owned();
    let added = succeeds(w, &["pin", "add", "--room", &room, PIN])?;
    let first = added.trim().strip_prefix("pinned at ");
    let first = first.ok_or_else(|| format!("no address in {added:?}"))?;

    Ok((room, first.to_owned()))
}

/// The address of the `n`th version of the pin at `first`, whose edits
/// alone follow it in its room's device seat's writer.
fn version_of(first: &str, n: u64) -> Result<String, String> {
    let (pin, _) = Address::parse(first).map_err(|e| e.to_string())?;

    Ok(format!("{}:{}", pin.writer, pin.seq.get() + n - 1))
}

#[then(
    regex = r"^a cut quarantine names, for each other room holding a pin with a version its selector matches, the newest version of those pins it had seen$"
)]
fn a_cut_names_the_newest_versions_it_had_seen(w: &mut World) -> Result<(), String> {
    let (_, first) = pinned_in_a_room(w, "named")?;
    succeeds(w, &["pin", "edit", &first, EDITED])?;
    let second = version_of(&first, 2)?;

    // The pin restores by its second version, so one of the first is cut.
    succeeds(w, &["quarantine", "add", "--range", &first])?;

    last_quarantine_is(w, "cut")?;
    let (_, act) = last_act(w, "quarantine_add")?;
    if act["seen"] == json!([second]) {
        return Ok(());
    }

    Err(format!("it names {} as seen, not {second}", act["seen"]))
}

#[then(
    regex = r"^a cut quarantine whose named versions do not read counts as having seen every version$"
)]
fn a_cut_that_does_not_read_had_seen_every_version(w: &mut World) -> Result<(), String> {
    let (room, first) = pinned_in_a_room(w, "damaged")?;
    succeeds(w, &["quarantine", "add", "--range", &first])?;
    // Nothing of the room restores now, so one of the room is a cut act.
    succeeds(w, &["quarantine", "add", "--room", &room])?;
    last_quarantine_is(w, "cut")?;
    succeeds(w, &["pin", "edit", &first, EDITED])?;
    succeeds(w, &["pin", "edit", &first, PIN])?;
    let third = version_of(&first, 3)?;
    damage_quarantine_of(w, &room, "seen")?;

    // It spares the version the pin restores by, and no longer the second,
    // which was recorded after it.
    restores_by(w, &first, Some(3))?;
    succeeds(w, &["quarantine", "add", "--range", &third])?;
    last_quarantine_is(w, "widening")?;
    restores_by(w, &first, None)
}

/// Has `field` of the one quarantine of the room `room` not read.
fn damage_quarantine_of(w: &World, room: &str, field: &str) -> Result<(), String> {
    let damage = "UPDATE events SET content = json_set(content, ?2, 'x') \
                  WHERE json_valid(content) AND json_extract(content, '$.selector.room') = ?1";
    let conn = rusqlite::Connection::open(home(w)?.store()).map_err(|e| e.to_string())?;
    let damaged = conn
        .execute(damage, [room, &format!("$.{field}")])
        .map_err(|e| e.to_string())?;
    if damaged == 1 {
        return Ok(());
    }

    Err(format!("{damaged} quarantines were damaged, not one"))
}

#[then(
    regex = r"^a widening quarantine whose selector does not read keeps every pin version out of a restore block until a release names the address of its act$"
)]
fn a_widening_one_that_does_not_read_covers_every_version(w: &mut World) -> Result<(), String> {
    let (room, _) = pinned_in_a_room(w, "unread")?;
    let (_, other) = pinned_in_a_room(w, "elsewhere")?;
    succeeds(w, &["quarantine", "add", "--room", &room])?;
    last_quarantine_is(w, "widening")?;
    restores_by(w, &other, Some(1))?;
    pinned(w, PIN)?;

    damage_quarantine_of(w, &room, "selector")?;

    restores_by(w, &other, None)?;
    restore_block_holds(w, &[])?;

    let act = last_quarantine_act(w)?;
    succeeds(w, &["quarantine", "release", "--range", &act])?;
    restores_by(w, &other, Some(1))
}

/// The address `parinn quarantine list` gives the last quarantine, one
/// that stands by the range of its act.
fn last_quarantine_act(w: &mut World) -> Result<String, String> {
    let shown = succeeds(w, &["quarantine", "list", "--json"])?;
    let listed: Value = serde_json::from_str(&shown).map_err(|e| e.to_string())?;
    let last = listed["quarantines"].as_array().and_then(|all| all.last());
    let range = last.map(|held| &held["selector"]);
    let act = range.and_then(|r| Some(format!("{}:{}", r["writer"].as_str()?, r["first"])));

    act.ok_or_else(|| format!("no range is listed last: {shown}"))
}

#[then(
    regex = r#"^while a widening quarantine's selector does not read, every recall tool and "parinn event" at a terminal refuse in fixed text naming the address of its act, audited and counted, until a release names it$"#
)]
fn a_widening_one_that_does_not_read_refuses_recall(w: &mut World) -> Result<(), String> {
    let (room, pin) = pinned_in_a_room(w, "unread recall")?;
    succeeds(w, &["quarantine", "add", "--room", &room])?;
    last_quarantine_is(w, "widening")?;
    let own = pinned(w, PIN)?;
    let calls = [
        ("event_search", json!({"query": "main"})),
        ("event_expand", json!({"range": own})),
        ("event_get", json!({"address": own})),
        ("landmark_list", json!({})),
        ("pin_list", json!({})),
        ("stat_list", json!({})),
    ];
    let at_terminal = ["event", "expand", own.as_str()];
    recall_answers(w, &calls)?;
    succeeds(w, &at_terminal)?;

    damage_quarantine_of(w, &room, "selector")?;

    let act = last_quarantine_act(w)?;
    let before = audited(w, "recall_refused")?;
    for (tool, arguments) in &calls {
        let answer = call_tool(w, tool, arguments.clone())?;
        if !answer.is_error || !answer.text.contains(&format!("--range {act}")) {
            return Err(format!("{tool} did not refuse: {}", answer.text));
        }
    }
    run_core_at_terminal(w, &at_terminal)?;
    let out = last_run(w)?;
    // A terminal shows both streams as one.
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() || said.contains(PIN) || !said.contains(&format!("--range {act}")) {
        return Err(format!("parinn {at_terminal:?} did not refuse: {said}"));
    }
    let refused = audited(w, "recall_refused")? - before;
    if refused != calls.len() + 1 {
        return Err(format!("{refused} refusals are audited, not each one"));
    }

    succeeds(w, &["quarantine", "release", "--range", &act])?;
    recall_answers(w, &calls)?;
    succeeds(w, &at_terminal)?;
    restores_by(w, &pin, Some(1))
}

/// Fails unless each of `calls` is answered.
fn recall_answers(w: &mut World, calls: &[(&str, Value)]) -> Result<(), String> {
    for (tool, arguments) in calls {
        let answer = call_tool(w, tool, arguments.clone())?;
        if answer.is_error {
            return Err(format!("{tool} is refused: {}", answer.text));
        }
    }

    Ok(())
}

/// Fails unless the pin list has the pin at `address` restore by its
/// `version`th version, or by none. The list shows no text a quarantine
/// matches, one that still restores included (VIEW-11).
fn restores_by(w: &mut World, address: &str, version: Option<u64>) -> Result<(), String> {
    let shown = succeeds(w, &["pin", "list", "--json"])?;
    let listed: Value = serde_json::from_str(&shown).map_err(|e| e.to_string())?;
    let mut pins = listed["pins"].as_array().into_iter().flatten();
    let pin = pins
        .find(|p| p["address"] == address)
        .ok_or_else(|| format!("the pin list holds no pin at {address}: {shown}"))?;
    if pin["restoring_version"] == json!(version) {
        return Ok(());
    }

    Err(format!("{pin} does not restore by version {version:?}"))
}

/// Withdraws the risk acceptance and fails unless the quarantine `add`
/// is then refused as a widening act is: it names each open residual risk
/// and each run that leaves them open (OWN-12), and is not recorded.
fn refused_while_risks_are_open(w: &mut World, add: &[&str]) -> Result<(), String> {
    succeeds(w, &["risk-acceptance", "withdraw"])?;
    er(w).accepted = false;
    let before = last_act(w, "quarantine_add")?;
    run_core_at_terminal(w, add)?;
    let out = last_run(w)?;
    let shown = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Err(format!("parinn {add:?} needed no risk acceptance: {shown}"));
    }
    let OpenRisks { risks, runs, .. } =
        open_residual_risks(&open(w)?).map_err(|e| e.to_string())?;
    if risks.is_empty() || runs.is_empty() {
        return Err("no run leaves a residual risk open for the refusal to name".to_owned());
    }
    let risks = risks.iter().map(ToString::to_string);
    let mut named = risks.chain(runs.iter().map(ToString::to_string));
    if let Some(unnamed) = named.find(|n| !shown.contains(n)) {
        return Err(format!("the refusal does not name {unnamed:?}: {shown}"));
    }
    if last_act(w, "quarantine_add")? != before {
        return Err("the refused quarantine is recorded".to_owned());
    }

    Ok(())
}

#[then(
    regex = r#"^releasing the quarantine, a widening principal act, is recorded as an "operator" event the same way$"#
)]
fn release_is_recorded(w: &mut World) -> Result<(), String> {
    // Before the release the held events answer quarantine markers: a
    // recall that read none would pass the check after it vacuously.
    let (before, _) = events(w)?;
    let mut marked = 0;
    for writer in before.iter().map(|e| e.writer).collect::<BTreeSet<_>>() {
        let seen = recall_all(w, writer)?;
        marked += seen.markers.len();
    }
    if marked == 0 {
        return Err("no quarantine marker stands before the release".to_owned());
    }
    let mut args = vec!["quarantine".to_owned(), "release".to_owned()];
    args.extend(er(w).added.clone());
    let shown: Vec<&str> = args.iter().map(String::as_str).collect();
    run_core_at_terminal(w, &shown)?;
    expect_success(w, "parinn quarantine release")?;
    let (provenance, act) = last_act(w, "quarantine_release")?;
    if provenance != Provenance::Operator || act["class"] != "widening" {
        return Err(format!(
            "the release is a {} {} act",
            act["class"],
            provenance.name()
        ));
    }
    // The release gave the events back to recall.
    let selector = er(w).selector.clone().ok_or("no step chose a selector")?;
    let (events, _) = events(w)?;
    let writers: BTreeSet<WriterId> = events.iter().map(|e| e.writer).collect();
    for writer in writers {
        let seen = recall_all(w, writer)?;
        if let Some(mark) = seen.markers.first() {
            return Err(format!(
                "{selector:?} is released, yet {mark:?} stays held back"
            ));
        }
    }

    Ok(())
}

// ---------------------------------------------------------------- REC-17

#[given(
    regex = r"^a home whose record contains (\d+) events, of which seq (\d+)-(\d+) have since been purged$"
)]
fn forty_events(w: &mut World, count: u64, from: u64, to: u64) -> Result<(), String> {
    let lines: Vec<Value> = (1..=count)
        .map(|n| {
            let text = format!("confidential note {n}: zebra-secret-{n}");
            json!({"type": "x", "uuid": format!("forty-{n}"), "sessionId": "forty", "text": text})
        })
        .collect();
    let dir = w.home.join(".claude").join("projects").join("-w-app");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("forty.jsonl");
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(&path, text).map_err(|e| e.to_string())?;
    name_transcript(w, "forty", path.clone());
    ingest(w, &path)?;
    crate::recall::record_runs(w)?;
    let store = open(w)?;
    let run = store.ingested_runs().map_err(|e| e.to_string())?.remove(0);
    let log = store.log(run.writer).map_err(|e| e.to_string())?;
    if log.len() as u64 != count {
        return Err(format!(
            "the run holds {} events, wanting {count}",
            log.len()
        ));
    }
    let originals: Vec<Original> = log
        .iter()
        .filter(|s| (from..=to).contains(&s.link.header.address.seq.get()))
        .map(|s| {
            Ok(Original {
                seq: s.link.header.address.seq.get(),
                content: s.content.clone().ok_or("an event holds no content")?,
                key: s
                    .commitment_key
                    .as_ref()
                    .ok_or("an event holds no key")?
                    .to_hex(),
            })
        })
        .collect::<Result<_, String>>()?;
    drop(store);
    accept_risks(w)?;
    let range = format!("{}:{from}-{to}", run.writer);
    run_core_at_terminal(w, &["purge", "--range", &range])?;
    expect_success(w, "parinn purge")?;
    let steps = er(w);
    steps.purged = originals;
    steps.writer = Some(run.writer);

    Ok(())
}

#[then(
    regex = r"^every event carries a commitment to its canonical content under a random per-event key of at least 256 bits, stored with the content and absent from its chained header$"
)]
fn commitments_and_keys(w: &mut World) -> Result<(), String> {
    let writer = er(w).writer.ok_or("no step purged a range")?;
    let log = open(w)?.log(writer).map_err(|e| e.to_string())?;
    let mut keys = BTreeSet::new();
    for stored in &log {
        let header = &stored.link.header;
        let (Some(content), Some(key)) = (&stored.content, &stored.commitment_key) else {
            continue;
        };
        if key.as_bytes().len() * 8 < 256 {
            return Err(format!("{} has a key of under 256 bits", header.address));
        }
        let opens = commit(key, content).map_err(|e| e.to_string())? == header.commitment;
        if !opens {
            return Err(format!("{} does not open its commitment", header.address));
        }
        if header.canonical().contains(&key.to_hex()) {
            return Err(format!("{} carries its key in its header", header.address));
        }
        if !keys.insert(key.to_hex()) {
            return Err(format!(
                "{} shares its key with another event",
                header.address
            ));
        }
    }
    let purged = er(w).purged.len();
    if keys.len() + purged != log.len() {
        return Err(format!(
            "{} events hold a key and {purged} were purged, of {}",
            keys.len(),
            log.len()
        ));
    }

    Ok(())
}

#[then(
    regex = r"^the hash chain, every tombstone and every exported structure refer to event content, structural fields included, only through the commitment, but for the structural fields, provenance and recorder a tombstone keeps of a purged act, tombstone or event the key set holds$"
)]
fn only_through_the_commitment(w: &mut World) -> Result<(), String> {
    let writer = er(w).writer.ok_or("no step purged a range")?;
    let store = open(w)?;
    let log = store.log(writer).map_err(|e| e.to_string())?;
    let links: Vec<_> = log.iter().map(|s| s.link.clone()).collect();
    chain::check_writer(writer, &links).map_err(|e| e.to_string())?;
    let node = administration::node::Node::find(&home(w)?, &store).map_err(|e| e.to_string())?;
    let tombstones: Vec<Value> = store
        .log(node.device_writer())
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|s| s.link.header.kind == EventKind::Tombstone)
        .filter_map(|s| s.content)
        .collect();
    if tombstones.is_empty() {
        return Err("the purge recorded no tombstone".to_owned());
    }
    let allowed = [
        "writer",
        "first",
        "last",
        "count",
        "reason",
        "commitments",
        "policy",
    ];
    let words: Vec<String> = er(w)
        .purged
        .iter()
        .flat_map(|o| [o.content.to_string(), format!("zebra-secret-{}", o.seq)])
        .collect();
    for tombstone in &tombstones {
        let object = tombstone.as_object().ok_or("a tombstone is no object")?;
        if let Some(extra) = object.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(format!("a tombstone holds the field {extra:?}"));
        }
        let text = tombstone.to_string();
        if let Some(word) = words.iter().find(|word| text.contains(word.as_str())) {
            return Err(format!("a tombstone holds {word:?}"));
        }
    }
    // M1 exports nothing: no structure leaves the home to name content.
    Ok(())
}

#[then(regex = r"^the commitment keys of seq (\d+)-(\d+) were erased with their content$")]
fn keys_erased(w: &mut World, from: u64, to: u64) -> Result<(), String> {
    let writer = er(w).writer.ok_or("no step purged a range")?;
    let log = open(w)?.log(writer).map_err(|e| e.to_string())?;
    for stored in log
        .iter()
        .filter(|s| (from..=to).contains(&s.link.header.address.seq.get()))
    {
        if stored.commitment_key.is_some() || stored.content.is_some() || stored.payload.is_some() {
            return Err(format!(
                "{} keeps its key or content",
                stored.link.header.address
            ));
        }
    }
    let needles: Vec<Vec<u8>> = er(w)
        .purged
        .iter()
        .map(|o| o.key.as_bytes().to_vec())
        .collect();
    match found_in_home(w, &needles)? {
        Some(found) => Err(format!("a purged event's key remains: {found}")),
        None => Ok(()),
    }
}

#[then(regex = r"^no retained or exported value confirms a guess at the purged content$")]
fn no_guess_confirmed(w: &mut World) -> Result<(), String> {
    use ::record::digest::Digest;
    let purged = er(w).purged.clone();
    if purged.is_empty() {
        return Err("no step purged a range".to_owned());
    }
    let mut needles: Vec<Vec<u8>> = Vec::new();
    for original in &purged {
        let canonical =
            ::record::canonical::encode(&original.content).map_err(|e| e.to_string())?;
        let text = original.content.as_str().map_or_else(
            || {
                original.content["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            },
            str::to_owned,
        );
        // The content itself, and every unkeyed hash of a guess at it: a
        // retained value equal to one would confirm the guess.
        needles.push(text.as_bytes().to_vec());
        needles.push(canonical.as_bytes().to_vec());
        for guess in [
            canonical.as_bytes(),
            text.as_bytes(),
            format!("{text}\n").as_bytes(),
        ] {
            needles.push(Digest::of(&[guess]).to_hex().into_bytes());
        }
    }
    if let Some(found) = found_in_home(w, &needles)? {
        return Err(format!("a retained value confirms a guess: {found}"));
    }
    crate::erasure_prefix::closed(w)
}
