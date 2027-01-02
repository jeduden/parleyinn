//! What `parinn landmark list` shows of the harness session that
//! [`crate::landmarks_session`] plays, and what it goes on to do: the
//! `When` and `Then` steps of `features/landmarks.feature` (LMK-01). The steps know each line by its label and each run by its
//! lines, so a run whose name is shown as a hash is still found.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::time::Duration;

use ::record::event::{EventKind, Provenance};
use audit::log::Log;
use cucumber::{then, when};
use ingest::run::RunKey;
use serde_json::Value;

use crate::World;
use crate::erasure::{accept_risks, expect_success};
use crate::landmarks_session::{
    BACKGROUND, CHILD, EIGHTH, FIFTH, FOREGROUND, FOURTH, IDENTITY, SIXTH, THIRD,
};
use crate::landmarks_story::{
    Agent, MAIN, Story, append, connection, end, observe_end, resume, stop, transcript, type_in,
};
use crate::live::store;
use crate::record::{home, last_run, run_core, run_core_at_terminal};
use crate::record_live::witnessed;

/// What the audit entry of a run end the store refused says while the MCP
/// server runs, and as it stops.
const TRIED_AGAIN: &str = "a run end could not be recorded; it is tried again later";
const AT_STOP: &str = "a run end could not be recorded before the MCP server stopped";

/// What the steps track.
#[derive(Debug, Default)]
pub struct Landmarks {
    pub story: Story,
}

/// The harness session's lines.
pub fn story(w: &mut World) -> &mut Story {
    &mut w.section::<Landmarks>().story
}

// ------------------------------------------------------------ the record

/// One line the record holds, and where.
#[derive(Debug, Clone)]
struct Recorded {
    agent: Agent,
    label: &'static str,
    provenance: Provenance,
}

/// The lines the record holds, by address.
fn lines(w: &mut World) -> Result<BTreeMap<String, Recorded>, String> {
    let store = store(w)?;
    let mut found = BTreeMap::new();
    for writer in store.writers().map_err(|e| e.to_string())? {
        for event in store.log(writer).map_err(|e| e.to_string())? {
            let header = event.link.header;
            let content = event.content.unwrap_or_default();
            let line: Value = content["text"]
                .as_str()
                .and_then(|t| serde_json::from_str(t).ok())
                .unwrap_or_default();
            let uuid = line["uuid"].as_str().unwrap_or_default();
            if let Some((agent, label)) = story(w).labelled(uuid) {
                let recorded = Recorded {
                    agent,
                    label,
                    provenance: header.provenance,
                };
                found.insert(header.address.to_string(), recorded);
            }
        }
    }
    Ok(found)
}

/// The addresses of the record's hook observations, which a span holds
/// beside its lines.
fn observations(w: &World) -> Result<BTreeSet<String>, String> {
    let store = store(w)?;
    let mut found = BTreeSet::new();
    for writer in store.writers().map_err(|e| e.to_string())? {
        for event in store.log(writer).map_err(|e| e.to_string())? {
            let header = event.link.header;
            if header.kind == EventKind::HookObservation {
                found.insert(header.address.to_string());
            }
        }
    }
    Ok(found)
}

/// One run end, its line by its label.
#[derive(Debug, Clone)]
pub struct End {
    last: String,
    cause: String,
    pub ended_by: Option<&'static str>,
}

/// The run ends that read, each of which a device seat must hold as a
/// structural event.
pub fn run_ends(w: &mut World) -> Result<Vec<End>, String> {
    let lines = lines(w)?;
    let mut found = Vec::new();
    for seat in store(w)?.seats().map_err(|e| e.to_string())? {
        for event in store(w)?.log(seat.writer).map_err(|e| e.to_string())? {
            let header = event.link.header;
            if header.kind != EventKind::RunEnd {
                continue;
            }
            let device = seat.certificate["seat_kind"] == "device";
            if !device || header.provenance != Provenance::Structural {
                return Err(format!(
                    "{} is no device seat's structural event",
                    header.address
                ));
            }
            let content = event.content.unwrap_or_default();
            let text = |key: &str| content[key].as_str().map(str::to_owned);
            let Some((last, cause)) = text("last").zip(text("cause")) else {
                continue;
            };
            let by = text("ended_by");
            let ended_by = by.as_ref().and_then(|a| lines.get(a)).map(|l| l.label);
            if by.is_some() != ended_by.is_some() {
                return Err(format!("{} names no line: {content}", header.address));
            }
            found.push(End {
                last,
                cause,
                ended_by,
            });
        }
    }
    Ok(found)
}

/// One span as the last list shows it, with the label of its first line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Shown {
    agent: Agent,
    first: &'static str,
    run: String,
    from: String,
    to: String,
    start: String,
    closed: bool,
    quarantined: u64,
    /// The labels of its lines.
    lines: Vec<&'static str>,
}

/// Lists the spans as the person does.
fn list(w: &mut World) -> Result<(), String> {
    run_core(w, &["landmark", "list", "--json"], None)?;
    expect_success(w, "parinn landmark list")
}

/// The list the last command printed.
fn listed(w: &mut World) -> Result<Value, String> {
    let out = last_run(w)?;
    serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("{e}: {}", String::from_utf8_lossy(&out.stderr)))
}

/// The writer and seq of an address.
fn place(address: &str) -> Result<(&str, u64), String> {
    address
        .rsplit_once(':')
        .and_then(|(writer, seq)| Some((writer, seq.parse().ok()?)))
        .ok_or_else(|| format!("{address} is no address"))
}

/// The spans the last command listed, each of one writer and of events
/// the record holds: the story's lines and hook observations.
fn shown(w: &mut World) -> Result<Vec<Shown>, String> {
    let (recorded, observed) = (lines(w)?, observations(w)?);
    let list = listed(w)?;
    let spans = list["spans"].as_array().ok_or("the list has no spans")?;
    let mut found = Vec::new();
    for span in spans {
        let text = |key: &str| span[key].as_str().unwrap_or_default().to_owned();
        let (from, to) = (text("from"), text("to"));
        let ((writer, first), (last_writer, last)) = (place(&from)?, place(&to)?);
        if writer != last_writer {
            return Err(format!("a span of two writers: {span}"));
        }
        let mut held = Vec::new();
        for seq in first..=last {
            let address = format!("{writer}:{seq}");
            match recorded.get(&address) {
                Some(line) => held.push(line),
                None if observed.contains(&address) => {}
                None => return Err(format!("the record holds no line at {address}: {span}")),
            }
        }
        let line = held.first().ok_or(format!("a span of no line: {span}"))?;
        if held.iter().any(|l| l.agent != line.agent) {
            return Err(format!("a span of two runs: {span}"));
        }
        found.push(Shown {
            agent: line.agent,
            first: line.label,
            run: text("run"),
            start: text("start"),
            closed: span["closed"] == true,
            quarantined: span["quarantined_events"].as_u64().unwrap_or_default(),
            lines: held.iter().map(|l| l.label).collect(),
            from,
            to,
        });
    }
    Ok(found)
}

/// The last span of `agent`'s run.
fn last_span(w: &mut World, agent: Agent) -> Result<Shown, String> {
    shown(w)?
        .into_iter()
        .rfind(|s| s.agent == agent)
        .ok_or_else(|| format!("no span of {agent:?}"))
}

/// What closes the span at `to`: the cause and line of the one run end
/// naming it.
fn end_at(w: &mut World, to: &str) -> Result<(String, Option<&'static str>), String> {
    let ends = run_ends(w)?;
    let naming: Vec<&End> = ends.iter().filter(|e| e.last == to).collect();
    match naming.as_slice() {
        [end] => Ok((end.cause.clone(), end.ended_by)),
        other => Err(format!("{to} is named by {other:?}")),
    }
}

/// Fails unless the last span of `agent`'s run is closed by a run end of
/// `cause` naming the line `by`, and no run end names one of `not`.
fn closed_by(
    w: &mut World,
    agent: Agent,
    (cause, by): (&str, Option<&str>),
    not: &[&str],
) -> Result<(), String> {
    let last = last_span(w, agent)?;
    if !last.closed {
        return Err(format!("the last span of {agent:?} is open: {last:?}"));
    }
    let (got_cause, got_by) = end_at(w, &last.to)?;
    if got_cause != cause || got_by != by {
        return Err(format!("{agent:?} was ended by {got_cause} at {got_by:?}"));
    }
    let named = run_ends(w)?;
    match named
        .iter()
        .find(|e| e.ended_by.is_some_and(|by| not.contains(&by)))
    {
        Some(end) => Err(format!("{end:?} names a line that ends no run")),
        None => Ok(()),
    }
}

/// Fails unless the span whose first line is `label` starts as `start`.
fn starts_as(w: &mut World, label: &str, start: &str) -> Result<(), String> {
    let spans = shown(w)?;
    let span = spans.iter().find(|s| s.first == label);
    match span {
        Some(span) if span.start == start => Ok(()),
        other => Err(format!("{label:?} starts {other:?}, not a {start}")),
    }
}

/// Fails if a span starts at one of `labels`, or the record holds no such
/// line.
fn start_nothing(w: &mut World, labels: &[&str]) -> Result<(), String> {
    let spans = shown(w)?;
    for label in labels {
        if !spans.iter().any(|s| s.lines.contains(label)) {
            return Err(format!("no span holds the line {label:?}"));
        }
        if let Some(span) = spans.iter().find(|s| s.first == *label) {
            return Err(format!("{label:?} starts a span: {span:?}"));
        }
    }
    Ok(())
}

/// The audit entries that count `counter` and say `detail`, when given.
fn audited(w: &World, counter: &str, detail: Option<&str>) -> Result<Vec<String>, String> {
    let entries = Log::new(home(w)?.audit())
        .entries()
        .map_err(|e| e.to_string())?;
    Ok(entries
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some(counter))
        .filter(|e| detail.is_none_or(|d| e.detail == d))
        .map(|e| e.operation)
        .collect())
}

// ------------------------------------------------------------- the spans

/// The first line of each span of the main run, and the span's start.
const MAIN_SPANS: &[(&str, &str)] = &[
    ("first task", "turn"),
    ("compaction", "compaction"),
    ("second task", "turn"),
    ("foreground call", "subagent_start"),
    ("foreground report", "subagent_end"),
    ("first line of the new seat", "writer_start"),
    ("background call", "subagent_start"),
    ("background end", "subagent_end"),
    ("continuing call", "subagent_start"),
    ("continued end", "subagent_end"),
    ("third call", "subagent_start"),
    ("third report", "subagent_end"),
    ("rival call", "subagent_start"),
    ("rival report", "subagent_end"),
    ("another call", "subagent_start"),
    ("fourth call", "subagent_start"),
    ("fourth report", "subagent_end"),
    ("fourth continuing call", "subagent_start"),
    ("fourth continued end", "subagent_end"),
    ("fifth call", "subagent_start"),
    ("child continuing call", "subagent_start"),
    ("fifth end", "subagent_end"),
    ("sixth call", "subagent_start"),
    ("sixth report", "subagent_end"),
    ("seventh call", "subagent_start"),
    ("seventh report", "subagent_end"),
    ("eighth call", "subagent_start"),
    ("eighth report", "subagent_end"),
];

/// The first line of each span of the subagents' runs, by run, and the
/// span's start.
const SUBAGENT_SPANS: &[(&str, &str)] = &[
    ("another task", "turn"),
    ("rival continuing call", "subagent_start"),
    ("rival continued end", "subagent_end"),
    ("background task", "turn"),
    ("child task", "turn"),
    ("child message", "tool_turn"),
    ("eighth task", "turn"),
    ("first line that differs", "transcript_generation"),
    ("fifth task", "turn"),
    ("child start call", "subagent_start"),
    ("child end", "subagent_end"),
    ("foreground task", "turn"),
    ("continuing message", "tool_turn"),
    ("fourth task", "turn"),
    ("fourth message", "tool_turn"),
    ("rival message", "tool_turn"),
    ("seventh task", "turn"),
    ("late line", "after_run_end"),
    ("sixth task", "turn"),
    ("third task", "turn"),
];

#[then(
    regex = r#"^a new span starts at each turn of typed input or of a run's tool call, each compaction, each subagent start and end, and where the run's events move to its new run seat's writer, the last four kinds named "compaction", "subagent_start", "subagent_end" and "writer_start"$"#
)]
fn spans_start(w: &mut World) -> Result<(), String> {
    let spans = shown(w)?;
    let starts = |of_main: bool| -> Vec<(&str, &str)> {
        let of = spans.iter().filter(|s| (s.agent == MAIN) == of_main);
        of.map(|s| (s.first, s.start.as_str())).collect()
    };
    let (main, subagents) = (starts(true), starts(false));
    if main != MAIN_SPANS {
        return Err(format!("the main run's spans start at {main:?}"));
    }
    if subagents != SUBAGENT_SPANS {
        return Err(format!("the subagents' spans start at {subagents:?}"));
    }
    Ok(())
}

#[then(
    regex = r#"^a typed line the record does not classify "user", and each subagent's delegated task, starts a span named "turn", never "user_turn", and the message continuing the foreground subagent, although it follows its run's end, one named "tool_turn"$"#
)]
fn named_turns(w: &mut World) -> Result<(), String> {
    let recorded = lines(w)?;
    for label in ["first task", "second task"] {
        let line = recorded.values().find(|l| l.label == label);
        if line.is_none_or(|l| l.provenance == Provenance::User) {
            return Err(format!("the record classifies {label:?} `user`: {line:?}"));
        }
        starts_as(w, label, "turn")?;
    }
    for label in [
        "foreground task",
        "background task",
        "third task",
        "fourth task",
        "another task",
        "fifth task",
        "child task",
        "sixth task",
        "seventh task",
        "eighth task",
    ] {
        starts_as(w, label, "turn")?;
    }
    let spans = shown(w)?;
    if let Some(span) = spans.iter().find(|s| s.start == "user_turn") {
        return Err(format!("a span is a user turn: {span:?}"));
    }
    starts_as(w, "continuing message", "tool_turn")?;
    let before = spans.iter().find(|s| s.first == "foreground task");
    let before = before.ok_or("no span of the foreground task")?.to.clone();
    end_at(w, &before).map(drop)
}

#[then(
    regex = r#"^the seventh subagent's later line starts a span named "after_run_end", and the eighth's first line that differs one named "transcript_generation"$"#
)]
fn after_end_and_generation(w: &mut World) -> Result<(), String> {
    starts_as(w, "late line", "after_run_end")?;
    starts_as(w, "first line that differs", "transcript_generation")
}

#[then(regex = r"^neither the isMeta line nor the command output starts a span$")]
fn neither_starts(w: &mut World) -> Result<(), String> {
    start_nothing(w, &["isMeta line", "command output"])
}

#[then(regex = r"^the other tool's result starts no span and ends no subagent's run$")]
fn other_result_does_nothing(w: &mut World) -> Result<(), String> {
    start_nothing(w, &["other tool's result"])?;
    let ends = run_ends(w)?;
    match ends
        .iter()
        .find(|e| e.ended_by == Some("other tool's result"))
    {
        Some(end) => Err(format!("the other tool's result ended a run: {end:?}")),
        None => Ok(()),
    }
}

#[then(regex = r"^no span contains events of two writers$")]
fn one_writer_each(w: &mut World) -> Result<(), String> {
    // `shown` fails on a span of two; the run must have moved for that to
    // say anything.
    let spans = shown(w)?;
    let mut writers = Vec::new();
    for span in spans.iter().filter(|s| s.agent == MAIN) {
        writers.push(place(&span.from)?.0);
    }
    writers.dedup();
    if writers.len() == 2 {
        return Ok(());
    }
    Err(format!("the main run's spans lie in {writers:?} in turn"))
}

// ---------------------------------------------------------- the run ends

#[then(
    regex = r"^each run end lies in the node's device seat and names the address its run's last span closes at, its cause and, but for a harness session's end, the line that ended the run$"
)]
fn run_ends_name(w: &mut World) -> Result<(), String> {
    // `run_ends` fails on one outside a device seat.
    let spans = shown(w)?;
    let ends = run_ends(w)?;
    for end in &ends {
        let of_harness_session = end.cause == "harness_session_end";
        let closes = spans.iter().any(|s| s.closed && s.to == end.last);
        if !closes || of_harness_session == end.ended_by.is_some() {
            return Err(format!("{end:?} names no closed span's end, or no line"));
        }
    }
    for span in &spans {
        let later = |s: &&Shown| s.agent == span.agent;
        let last = spans.iter().rfind(later) == Some(span);
        if last && !ends.iter().any(|e| e.last == span.to) {
            return Err(format!("no run end names the last span {span:?}"));
        }
    }
    Ok(())
}

#[then(
    regex = r"^the foreground subagent's last span is closed by its subagent end, its report reaching the parent's transcript, and the run's last span by the end of its harness session, each recorded by the MCP server as a structural event$"
)]
fn foreground_and_main_close(w: &mut World) -> Result<(), String> {
    // Its last span when it reported; a later call continued it.
    let spans = shown(w)?;
    let reported = spans
        .iter()
        .find(|s| s.first == "foreground task")
        .ok_or("no span of the foreground subagent")?;
    let end = end_at(w, &reported.to)?;
    if end != ("subagent_result".to_owned(), Some("foreground report")) {
        return Err(format!("the foreground subagent was ended by {end:?}"));
    }
    closed_by(w, MAIN, ("harness_session_end", None), &[])
}

#[then(
    regex = r"^the background subagent's last span is closed by its second background-end line, not by its first, which is interim$"
)]
fn background_closes(w: &mut World) -> Result<(), String> {
    let by = ("background_end", Some("background end"));
    closed_by(w, BACKGROUND, by, &["interim end"])?;
    start_nothing(w, &["interim end"])
}

#[then(
    regex = r"^the continued subagent's run reopens, and its last span is closed again by the second background-end line naming the continuing call, not by the first, which is interim$"
)]
fn continued_closes_again(w: &mut World) -> Result<(), String> {
    let last = last_span(w, FOREGROUND)?;
    if last.first != "continuing message" {
        return Err(format!("the continued run's last span is {last:?}"));
    }
    let by = ("background_end", Some("continued end"));
    closed_by(w, FOREGROUND, by, &["interim continued end"])?;
    start_nothing(w, &["interim continued end"])
}

#[then(
    regex = r"^no report of the third subagent ends its run, though each starts a span of the parent's run$"
)]
fn third_not_ended(w: &mut World) -> Result<(), String> {
    let reports = ["third report", "rival report"];
    for report in reports {
        starts_as(w, report, "subagent_end")?;
    }
    closed_by(w, THIRD, ("harness_session_end", None), &reports)
}

#[then(
    regex = r"^the fourth subagent's last span is closed only by the end of its harness session, as nothing in the record orders the lines of two runs$"
)]
fn fourth_closes_with_its_harness_session(w: &mut World) -> Result<(), String> {
    let lines = [
        "fourth report",
        "fourth continued end",
        "rival continued end",
    ];
    closed_by(w, FOURTH, ("harness_session_end", None), &lines)
}

#[then(
    regex = r"^the fifth subagent's last span is closed by its background-end line, though the run of its own subagent, which another run continued since, is in the middle of a turn$"
)]
fn fifth_closes(w: &mut World) -> Result<(), String> {
    closed_by(w, FIFTH, ("background_end", Some("fifth end")), &[])?;
    closed_by(w, CHILD, ("harness_session_end", None), &["child end"])
}

#[then(
    regex = r"^the refused run end is counted, audited and recorded once the store takes it, and the one that does not read is counted, audited and closes no span$"
)]
fn refused_and_unread(w: &mut World) -> Result<(), String> {
    let refused = audited(w, "live_ingest_failed", Some(TRIED_AGAIN))?;
    let ends = run_ends(w)?;
    let recorded = ends
        .iter()
        .filter(|e| e.ended_by == Some("foreground report"))
        .count();
    if refused != ["mcp"] || recorded != 1 {
        return Err(format!(
            "the refused run end was audited by {refused:?} and recorded {recorded} times"
        ));
    }
    let unread = audited(w, "run_end_unread", None)?;
    for operation in ["mcp", "landmark list"] {
        if !unread.iter().any(|o| o == operation) {
            return Err(format!("{operation} audited no unread run end: {unread:?}"));
        }
    }
    // It names the main run's first event, where no span may close.
    let first = shown(w)?.into_iter().find(|s| s.first == "first task");
    let first = first.ok_or("no span of the first task")?;
    if first.from == first.to || first.lines.len() < 4 {
        return Err(format!("the unread run end split {first:?}"));
    }
    Ok(())
}

#[then(regex = r#"^the sixth subagent's run is shown as "<field:HASH8>"$"#)]
fn sixth_shown_as_hash(w: &mut World) -> Result<(), String> {
    let run = last_span(w, SIXTH)?.run;
    is_hash(w, &run, SIXTH)
}

/// Fails unless `run` is the hash that stands for the name of `agent`'s
/// run, in the form `<field:HASH8>`.
fn is_hash(w: &mut World, run: &str, agent: Agent) -> Result<(), String> {
    let key = RunKey {
        harness_session: story(w).harness_session.clone(),
        agent_id: agent.map(str::to_owned),
    };
    let hash = run
        .strip_prefix("<field:")
        .and_then(|r| r.strip_suffix('>'));
    if run == key.shown_as_hash() && hash.is_some_and(|h| h.len() == 8) {
        return Ok(());
    }
    Err(format!("the run of {agent:?} is shown as {run:?}"))
}

// --------------------------------------------- the harness session goes on

#[when(
    regex = r#"^the harness session is resumed and the person runs "parinn landmark list --json"$"#
)]
fn resumed(w: &mut World) -> Result<(), String> {
    resume(w, "third request")?;
    list(w)
}

/// Fails unless the main run's last span starts at `label` and is open.
fn open_at(w: &mut World, label: &str) -> Result<(), String> {
    let last = last_span(w, MAIN)?;
    if last.closed || !last.lines.contains(&label) {
        return Err(format!("the run's last span is {last:?}"));
    }
    Ok(())
}

#[then(
    regex = r"^the run's last span is open, as the harness session's latest start observation follows its end observation in hook order$"
)]
fn open_again(w: &mut World) -> Result<(), String> {
    open_at(w, "third request")
}

#[when(
    regex = r#"^the harness session ends again and the person runs "parinn landmark list --json"$"#
)]
fn ends_again(w: &mut World) -> Result<(), String> {
    end(w)?;
    list(w)
}

/// How many run ends of a harness session's end name an event of the main
/// run.
fn harness_session_ends(w: &mut World) -> Result<usize, String> {
    let spans = shown(w)?;
    let ends = run_ends(w)?;
    Ok(ends
        .iter()
        .filter(|e| e.cause == "harness_session_end")
        .filter(|e| spans.iter().any(|s| s.agent == MAIN && s.to == e.last))
        .count())
}

#[then(regex = r"^the run's last span is closed by that end, recorded as a second run end$")]
fn closed_by_the_second(w: &mut World) -> Result<(), String> {
    closed_by(w, MAIN, ("harness_session_end", None), &[])?;
    match harness_session_ends(w)? {
        2 => Ok(()),
        n => Err(format!("the run's harness session ended it {n} times")),
    }
}

/// A line no read takes, as it is not UTF-8.
const UNREADABLE: &[u8] = b"\xff\n";

#[when(
    regex = r"^the harness session is resumed and ends once more, a transcript first failing to read as its MCP server stops$"
)]
fn fails_as_it_stops(w: &mut World) -> Result<(), String> {
    resume(w, "fourth request")?;
    observe_end(w)?;
    // A poll that reads the main transcript waits for the store's write
    // lock until the server was told to stop, and then reads no further:
    // the first to read the eighth subagent's transcript is the stop.
    let lock = connection(w)?;
    lock.execute_batch("BEGIN IMMEDIATE")
        .map_err(|e| e.to_string())?;
    type_in(w, "last request")?;
    std::thread::sleep(Duration::from_millis(500));
    append(w, EIGHTH, UNREADABLE)?;
    let released = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        drop(lock);
    });
    stop(w)?;
    released
        .join()
        .map_err(|_| "the lock was not released".to_owned())
}

#[then(
    regex = r"^that server records no run end, which is counted and audited, and the run's last span stays open until the harness session is resumed and ends again, and its later MCP server records that end$"
)]
fn recorded_by_the_later_server(w: &mut World) -> Result<(), String> {
    list(w)?;
    open_at(w, "last request")?;
    let missed = audited(w, "live_ingest_failed", Some(AT_STOP))?;
    if harness_session_ends(w)? != 2 || missed != ["mcp"] {
        return Err(format!("the stop was audited by {missed:?}"));
    }
    let path = transcript(w, EIGHTH)?;
    let mut held = fs::read(&path).map_err(|e| e.to_string())?;
    held.truncate(held.len() - UNREADABLE.len());
    fs::write(&path, held).map_err(|e| e.to_string())?;
    resume(w, "final request")?;
    list(w)?;
    open_at(w, "final request")?;
    end(w)?;
    list(w)?;
    closed_by(w, MAIN, ("harness_session_end", None), &[])
}

// ------------------------------------------------- what moves no boundary

#[then(regex = r#"^after the person runs "parinn rebuild" the span boundaries are identical$"#)]
fn identical_after_rebuild(w: &mut World) -> Result<(), String> {
    let before = listed(w)?;
    run_core(w, &["rebuild"], None)?;
    expect_success(w, "parinn rebuild")?;
    // The record the run ends joined is whole too.
    run_core(w, &["verify"], None)?;
    expect_success(w, "parinn verify")?;
    list(w)?;
    same(&before, &listed(w)?)
}

fn same(before: &Value, after: &Value) -> Result<(), String> {
    if before == after {
        return Ok(());
    }
    Err(format!("the list {before} became {after}"))
}

#[then(regex = r"^after a node identity change the list shows the same spans$")]
fn same_after_identity_change(w: &mut World) -> Result<(), String> {
    let before = listed(w)?;
    let seats = store(w)?.seats().map_err(|e| e.to_string())?.len();
    fs::write(w.home.join(IDENTITY), "second\n").map_err(|e| e.to_string())?;
    run_core(w, &["ingest", "--all"], None)?;
    expect_success(w, "parinn ingest --all")?;
    if store(w)?.seats().map_err(|e| e.to_string())?.len() == seats {
        return Err("the node identity change started no device seat".to_owned());
    }
    list(w)?;
    same(&before, &listed(w)?)
}

/// The first line of each span that starts at a subagent's start or end,
/// with its start.
fn subagent_boundaries(w: &mut World) -> Result<Vec<(&'static str, String)>, String> {
    Ok(shown(w)?
        .into_iter()
        .filter(|s| s.start.starts_with("subagent_"))
        .map(|s| (s.first, s.start))
        .collect())
}

#[then(
    regex = r#"^in a home where only "parinn ingest" recorded the same transcripts, a span starts at each subagent start and end too$"#
)]
fn same_by_ingest_alone(w: &mut World) -> Result<(), String> {
    let served = subagent_boundaries(w)?;
    let other = w.home.join("ingest-only");
    let (main, subagents) = (transcript(w, MAIN)?, transcript(w, EIGHTH)?);
    for from in [main.parent(), subagents.parent()].into_iter().flatten() {
        let within = from.strip_prefix(&w.home).map_err(|e| e.to_string())?;
        let to = other.join(within);
        fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
            if entry.path().is_file() {
                fs::copy(entry.path(), to.join(entry.file_name())).map_err(|e| e.to_string())?;
            }
        }
    }
    let kept = (w.home.clone(), w.parinn_home.clone());
    (w.home, w.parinn_home) = (other.clone(), other.join(".parinn"));
    let ingested = ingested_boundaries(w);
    (w.home, w.parinn_home) = kept;
    let ingested = ingested?;
    if served.is_empty() || ingested != served {
        return Err(format!("{ingested:?} by ingest alone, served {served:?}"));
    }
    Ok(())
}

/// The boundaries `parinn ingest` alone leads to in the scenario's home.
fn ingested_boundaries(w: &mut World) -> Result<Vec<(&'static str, String)>, String> {
    run_core(w, &["ingest", "--all"], None)?;
    expect_success(w, "parinn ingest --all")?;
    for writer in store(w)?.writers().map_err(|e| e.to_string())? {
        if witnessed(w, writer)? {
            return Err(format!("an MCP server wrote {writer}"));
        }
    }
    list(w)?;
    subagent_boundaries(w)
}

#[then(
    regex = r#"^once the person quarantines an event of a span and purges a transcript line, "parinn landmark list --json" shows that span with the same address range, "quarantined_events" 1 and its run as "<field:HASH8>", and "purged_transcript_lines" 1, no span starting for the purged line's turn or run$"#
)]
fn quarantined_and_purged(w: &mut World) -> Result<(), String> {
    list(w)?;
    let before = shown(w)?;
    let recorded = lines(w)?;
    let address = |label: &str| {
        let found = recorded.iter().find(|(_, l)| l.label == label);
        found
            .map(|(address, _)| address.clone())
            .ok_or_else(|| format!("the record holds no line {label:?}"))
    };
    // The one line of the third subagent's run.
    let (held, erased) = (address("first reply")?, address("third task")?);
    accept_risks(w)?;
    for command in [["quarantine", "add"].as_slice(), &["purge"]] {
        let at = if command[0] == "purge" {
            &erased
        } else {
            &held
        };
        let (_, seq) = place(at)?;
        let range = format!("{at}-{seq}");
        let args = [command, &["--range", &range]].concat();
        run_core_at_terminal(w, &args)?;
        expect_success(w, &format!("parinn {}", args.join(" ")))?;
    }
    list(w)?;
    if listed(w)?["purged_transcript_lines"] != 1 {
        return Err(format!("the list counts no purged line: {}", listed(w)?));
    }
    let mut want: Vec<Shown> = before.into_iter().filter(|s| s.agent != THIRD).collect();
    let mut after = shown(w)?;
    let span = after.iter_mut().find(|s| s.first == "first task");
    let span = span.ok_or("the quarantine hid a span")?;
    is_hash(w, &span.run, MAIN)?;
    let wanted = want.iter_mut().find(|s| s.first == "first task");
    let wanted = wanted.ok_or("no span of the first task")?;
    wanted.run.clone_from(&span.run);
    wanted.quarantined = 1;
    if after == want {
        return Ok(());
    }
    Err(format!("the spans {want:?} became {after:?}"))
}
