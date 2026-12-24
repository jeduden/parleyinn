//! The steps of REC-28: the hook handlers of the built core record the
//! worktree digest and the hook order of a harness session's start
//! observations, its end observation, a worktree match, and ingest a
//! completion event, all as structural fields, read back from the writer
//! logs.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use ::record::event::EventKind;
use audit::log::Log;
use cucumber::{given, then, when};
use harness_contract::recording;
use key::key_store::Entry;
use key::signing::DeviceKey;
use serde_json::{Value, json};
use store::Store;

use crate::World;
use crate::record::{first_start, home, last_run, run_core, run_core_with};
use crate::record_fixture::{
    AGENT, CHECK, EARLIER, OTHER, SESSION, append, bash_lines, call_input, end_session, make,
    setup, start_session, state, tree_is,
};
use crate::record_hooks::{counted, session_path, session_start};
use crate::record_worktree::other_call;

/// The harness session of the start and end rows.
const RUN: &str = "5e55a0de-0000-4000-8000-000000000028";
/// The harness session started beside it, at the worktree's root.
const AT_ROOT: &str = "5e55a0de-0000-4000-8000-000000000128";
/// One started in another worktree.
const ELSEWHERE: &str = "5e55a0de-0000-4000-8000-000000000228";
/// One that ended as it should, beside the one that did not.
const ENDED: &str = "5e55a0de-0000-4000-8000-000000000328";

/// What the REC-28 steps track.
#[derive(Debug, Default)]
struct Planned {
    repo: PathBuf,
    /// The harness session the row is about.
    session: String,
    /// Each hook handler run as its exit status, stdout and stderr.
    hooks: Vec<(Option<i32>, Vec<u8>, Vec<u8>)>,
    /// The tool-use id an ingest row's line names.
    named: String,
}

fn planned(w: &mut World) -> &mut Planned {
    w.section::<Planned>()
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[given(regex = r"^a harness session on a git worktree$")]
fn session_on_worktree(w: &mut World) -> Result<(), String> {
    // The device key that keys a worktree digest.
    first_start(w)?;
    let repo = w.home.join("w").join("start");
    crate::record_fixture::clone(w, &repo)?;
    let steps = planned(w);
    steps.repo = repo;
    RUN.clone_into(&mut steps.session);
    Ok(())
}

/// Runs the hook handler `hook` on `input` and keeps what it answered.
fn run(w: &mut World, hook: &str, input: &Value, extra: &[(&str, &str)]) -> Result<(), String> {
    run_core_with(
        w,
        &["hook", hook],
        Some(input.to_string().as_bytes()),
        extra,
    )?;
    let out = last_run(w)?;
    let answer = (out.status.code(), out.stdout.clone(), out.stderr.clone());
    planned(w).hooks.push(answer);
    Ok(())
}

/// Writes `lines` as the transcript of harness session `session`.
fn transcript(w: &World, session: &str, lines: &[Value]) -> Result<PathBuf, String> {
    let path = session_path(w, session)?;
    let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(&path, body).map_err(err)?;
    Ok(path)
}

/// A typed line of harness session `session`, numbered `n`.
fn typed(session: &str, n: u64, text: &str) -> Result<Value, String> {
    let prompt = format!("p-{n}");
    let mut line = testkit::transcript::typed_line(text, &prompt, "typed", session)?;
    // A `uuid` of its own across harness sessions, so no line repeats.
    let tail = u64::from_str_radix(&session[session.len() - 4..], 16).map_err(err)?;
    line["uuid"] = json!(testkit::transcript::uuid((tail << 16) + n));
    Ok(line)
}

/// Starts harness session `session` in `cwd`, with a transcript of one
/// typed line.
fn start(w: &mut World, session: &str, cwd: &std::path::Path) -> Result<(), String> {
    transcript(w, session, &[typed(session, 1, "go")?])?;
    let mut input = session_start(w, session, "startup")?;
    input["cwd"] = json!(cwd);
    run(w, "SessionStart", &input, &[])
}

/// Ingests every transcript, so each held observation reaches the record.
fn ingest_all(w: &mut World) -> Result<(), String> {
    run_core(w, &["ingest", "--all"], None)?;
    let out = last_run(w)?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "ingest failed: {}",
        String::from_utf8_lossy(&out.stderr)
    ))
}

#[when(regex = r#"^its "SessionStart" hook fires with a "cwd" inside the worktree$"#)]
fn starts_inside(w: &mut World) -> Result<(), String> {
    let repo = planned(w).repo.clone();
    start(w, RUN, &repo.join("src"))?;
    start(w, AT_ROOT, &repo)?;
    let other = w.home.join("w").join("other");
    crate::record_fixture::clone(w, &other)?;
    start(w, ELSEWHERE, &other)?;
    ingest_all(w)
}

#[when(
    regex = r#"^its "SessionStart" hook fires with a "cwd" through a symbolic link to the worktree's root$"#
)]
fn starts_through_link(w: &mut World) -> Result<(), String> {
    let repo = planned(w).repo.clone();
    let link = w.home.join("link");
    std::os::unix::fs::symlink(&repo, &link).map_err(err)?;
    start(w, RUN, &link)?;
    start(w, AT_ROOT, &repo)?;
    ingest_all(w)
}

#[when(regex = r#"^its "SessionStart" hook fires with a "cwd" in no worktree$"#)]
fn starts_in_no_worktree(w: &mut World) -> Result<(), String> {
    let plain = w.home.join("plain");
    fs::create_dir_all(&plain).map_err(err)?;
    start(w, RUN, &plain)?;
    ingest_all(w)
}

#[when(
    regex = r#"^its "SessionEnd" hook fires with the recorded Claude Code 2\.1\.296 input of "clear"$"#
)]
fn ends_with_recorded_clear(w: &mut World) -> Result<(), String> {
    let inputs = recording::hook_inputs(
        &testkit::repo_root().join("testdata/claude-code/2.1.296"),
        "clear",
    )?;
    let mut input = inputs
        .into_iter()
        .find(|i| i["hook_event_name"] == "SessionEnd" && i["reason"] == "clear")
        .ok_or("no recorded SessionEnd of clear")?;
    let session = input["session_id"].as_str().ok_or("no session")?.to_owned();
    input["transcript_path"] = json!(transcript(w, &session, &[typed(&session, 1, "go")?])?);
    run(w, "SessionEnd", &input, &[])?;
    planned(w).session = session;
    ingest_all(w)
}

/// The input of the `SessionEnd` hook of `session`, in the recorded shape.
fn end_input(w: &World, session: &str) -> Result<Value, String> {
    Ok(json!({
        "session_id": session,
        "transcript_path": session_path(w, session)?,
        "cwd": "/w/app",
        "hook_event_name": "SessionEnd",
        "reason": "other",
    }))
}

#[when(regex = r#"^its "SessionEnd" hook handler fails inside$"#)]
fn end_fails(w: &mut World) -> Result<(), String> {
    setup(w)?;
    let repo = state(w).repo.clone();
    start_session(w, SESSION, &repo, "startup", true)?;
    // A session that ended as it should before the check, and the one
    // whose end fails.
    start_session(w, ENDED, &repo, "startup", false)?;
    let (call, result) = bash_lines(w, ENDED, None, "toolu_ended", "echo ended", EARLIER)?;
    append(w, ENDED, None, &call)?;
    append(w, ENDED, None, &result)?;
    end_session(w, ENDED)?;
    start_session(w, OTHER, &repo, "startup", false)?;
    other_call(w, "toolu_other", EARLIER, true)?;
    let input = end_input(w, OTHER)?;
    run(
        w,
        "SessionEnd",
        &input,
        &[("PARINN_TEST_FAULT", "hook-panic")],
    )?;
    planned(w).session = OTHER.to_owned();

    let command = state(w).planned.clone();
    let (call, result) = bash_lines(w, SESSION, None, CHECK, &command, EARLIER)?;
    append(w, SESSION, None, &call)?;
    for event in ["PreToolUse", "PostToolUse"] {
        let input = call_input(event, SESSION, CHECK, &command, None, false);
        run(w, event, &input, &[])?;
    }
    append(w, SESSION, None, &result)?;
    make(w)
}

#[when(
    regex = r#"^its "SessionEnd" hook runs while another hook handler keeps the lock past the hook budget$"#
)]
fn end_while_locked(w: &mut World) -> Result<(), String> {
    let repo = planned(w).repo.clone();
    start(w, RUN, &repo)?;
    let input = end_input(w, RUN)?;
    // Another hook handler's recording, its transaction still open: the
    // lock the hook order is taken under.
    let other = rusqlite::Connection::open(home(w)?.store()).map_err(err)?;
    other.execute_batch("BEGIN IMMEDIATE").map_err(err)?;
    run(
        w,
        "SessionEnd",
        &input,
        &[(crate::record::HOOK_BUDGET, "400")],
    )?;
    other.execute_batch("ROLLBACK").map_err(err)?;
    ingest_all(w)
}

/// A subagent's `PreToolUse` input as Claude Code 2.1.337 recorded one,
/// made the planned check's call of `command` in `session`.
fn recorded_subagent_call(session: &str, command: &str) -> Result<Value, String> {
    let inputs = recording::hook_inputs(
        &testkit::repo_root().join("testdata/claude-code/2.1.337"),
        "subagent-default",
    )?;
    let mut input = inputs
        .into_iter()
        .find(|i| i["hook_event_name"] == "PreToolUse" && i["agent_id"].is_string())
        .ok_or("no recorded subagent PreToolUse")?;
    input["session_id"] = json!(session);
    input["agent_id"] = json!(AGENT);
    input["tool_use_id"] = json!(CHECK);
    input["tool_input"]["command"] = json!(command);
    Ok(input)
}

#[when(
    regex = r#"^a subagent's "PreToolUse" hook fires for a planned check's "Bash" call with the subagent's "agent_id"$"#
)]
fn subagent_check(w: &mut World) -> Result<(), String> {
    setup(w)?;
    let repo = state(w).repo.clone();
    start_session(w, SESSION, &repo, "startup", true)?;
    let command = state(w).planned.clone();
    let (call, _) = bash_lines(w, SESSION, None, "toolu_first", "echo one", EARLIER)?;
    append(w, SESSION, None, &call)?;
    let input = recorded_subagent_call(SESSION, &command)?;
    run(w, "PreToolUse", &input, &[])?;
    planned(w).session = SESSION.to_owned();
    ingest_all(w)
}

/// The lines of the recorded `-w-bg` transcript of Claude Code 2.1.296
/// whose background agent's end line it holds.
fn recorded_bg() -> Result<Vec<Value>, String> {
    recording::lines(&testkit::repo_root().join(
        "testdata/claude-code/2.1.296/transcripts/projects/-w-bg/\
         11c21cff-e184-47a3-8e99-1724125262c2.jsonl",
    ))
}

/// The recorded background-end line, and the tool-use id its opening
/// field names.
fn recorded_end() -> Result<(Value, String), String> {
    let line = recorded_bg()?
        .into_iter()
        .find(|l| l["type"] == "user" && l["origin"]["kind"] == "task-notification")
        .ok_or("no recorded background-end line")?;
    let id = line["message"]["content"]
        .as_str()
        .and_then(|c| c.split_once("<tool-use-id>"))
        .and_then(|(_, rest)| rest.split_once("</tool-use-id>"))
        .map(|(id, _)| id.to_owned())
        .ok_or("the line names no tool-use id")?;
    Ok((line, id))
}

#[when(
    regex = r#"^ingest reads the recorded Claude Code 2\.1\.296 transcript "-w-bg" with its background-end line$"#
)]
fn ingest_recorded_bg(w: &mut World) -> Result<(), String> {
    let lines = recorded_bg()?;
    let session = lines
        .iter()
        .find_map(|l| l["sessionId"].as_str())
        .ok_or("no session")?
        .to_owned();
    let (_, id) = recorded_end()?;
    transcript(w, &session, &lines)?;
    planned(w).named = id;
    ingest_all(w)
}

#[when(
    regex = r#"^ingest reads a "queue-operation" line whose content opens with "<task-notification>"$"#
)]
fn ingest_queued(w: &mut World) -> Result<(), String> {
    let queued = recorded_bg()?
        .into_iter()
        .find(|l| {
            l["type"] == "queue-operation"
                && l["content"]
                    .as_str()
                    .is_some_and(|c| c.starts_with("<task-notification>"))
        })
        .ok_or("no recorded queue-operation of a notification")?;
    let (_, id) = recorded_end()?;
    transcript(w, RUN, &[typed(RUN, 1, "go")?, queued])?;
    planned(w).named = id;
    ingest_all(w)
}

#[when(regex = r#"^ingest reads a typed prompt line whose text opens with "<task-notification>"$"#)]
fn ingest_typed_notification(w: &mut World) -> Result<(), String> {
    let text = "<task-notification>\n<task-id>a1</task-id>\n\
                <tool-use-id>toolu_typed</tool-use-id>\n";
    transcript(
        w,
        RUN,
        &[typed(RUN, 1, "an ordinary prompt")?, typed(RUN, 2, text)?],
    )?;
    planned(w).named = "toolu_typed".to_owned();
    ingest_all(w)
}

/// The secret an unreadable line carries, which redaction removes.
const SECRET: &str = "AKIAIOSFODNN7EXAMPLE";

#[when(regex = r"^ingest reads a background-end line whose opening fields do not read$")]
fn ingest_unreadable(w: &mut World) -> Result<(), String> {
    let (mut end, id) = recorded_end()?;
    end["message"]["content"] = json!(format!(
        "<task-notification>\n<tool-use-id>{id}</tool-use-id>\nUNREADABLE {SECRET} end"
    ));
    end["sessionId"] = json!(RUN);
    transcript(w, RUN, &[typed(RUN, 1, "go")?, end])?;
    planned(w).named = id;
    ingest_all(w)
}

/// An event's kind, its class (PRV-01) and its content.
type Logged = (EventKind, String, Value);

/// Every event of the writer logs: its kind, class and content.
fn events(w: &World) -> Result<Vec<Logged>, String> {
    let store = Store::open(&home(w)?.store()).map_err(err)?;
    let mut found = Vec::new();
    for writer in store.writers().map_err(err)? {
        for event in store.log(writer).map_err(err)? {
            if let Some(content) = event.content {
                let header = &event.link.header;
                found.push((header.kind, header.provenance.name(), content));
            }
        }
    }
    Ok(found)
}

/// The hook observations the record holds.
fn observations(w: &World) -> Result<Vec<Value>, String> {
    Ok(events(w)?
        .into_iter()
        .filter(|(kind, ..)| *kind == EventKind::HookObservation)
        .map(|(.., c)| c)
        .collect())
}

/// The observation of `hook` the record holds for `session`, the one only.
fn observation(w: &World, hook: &str, session: &str) -> Result<Value, String> {
    let found: Vec<Value> = observations(w)?
        .into_iter()
        .filter(|c| c["hook"] == hook && c["harness_session"] == session)
        .collect();
    match found.as_slice() {
        [one] => Ok(one.clone()),
        other => Err(format!("{hook} of {session}: {other:?}")),
    }
}

fn ordered(c: &Value) -> Result<(), String> {
    match c["hook_order"].as_u64() {
        Some(_) => Ok(()),
        None => Err(format!("no hook order: {c}")),
    }
}

/// The fingerprint of the home's device key.
fn device_fingerprint(w: &World) -> Result<String, String> {
    let device = DeviceKey::fetch(home(w)?.key_store().as_ref(), &Entry::device()).map_err(err)?;
    Ok(device.public().fingerprint().to_hex())
}

/// The digest a start observation of `session` keeps, with the device
/// key's fingerprint beside it.
fn digest_of(w: &World, session: &str) -> Result<String, String> {
    let start = observation(w, "SessionStart", session)?;
    ordered(&start)?;
    if start["digest_key"] != device_fingerprint(w)?.as_str() {
        return Err(format!("not the device key's fingerprint: {start}"));
    }
    match start["worktree_digest"].as_str() {
        Some(d) if d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()) => Ok(d.to_owned()),
        _ => Err(format!("no worktree digest: {start}")),
    }
}

#[then(
    regex = r"^the record holds a start observation keeping the worktree's digest, with the fingerprint of the device key that keys it, and its hook order$"
)]
fn holds_digest(w: &mut World) -> Result<(), String> {
    let inside = digest_of(w, RUN)?;
    let root = digest_of(w, AT_ROOT)?;
    let other = digest_of(w, ELSEWHERE)?;
    if inside != root || inside == other {
        return Err(format!(
            "digests: inside {inside}, root {root}, another worktree {other}"
        ));
    }
    Ok(())
}

#[then(
    regex = r#"^the record holds a start observation keeping the same worktree digest as one whose "cwd" is the root itself$"#
)]
fn holds_same_digest(w: &mut World) -> Result<(), String> {
    let (linked, root) = (digest_of(w, RUN)?, digest_of(w, AT_ROOT)?);
    if linked != root {
        return Err(format!("the link gives {linked}, the root {root}"));
    }
    Ok(())
}

#[then(
    regex = r"^the record holds a start observation keeping no worktree digest, and its hook order$"
)]
fn holds_no_digest(w: &mut World) -> Result<(), String> {
    let start = observation(w, "SessionStart", RUN)?;
    ordered(&start)?;
    match (start.get("worktree_digest"), start.get("digest_key")) {
        (None, None) => Ok(()),
        _ => Err(format!("a digest outside any worktree: {start}")),
    }
}

/// Whether any text in `value` satisfies `is`.
fn any_text(value: &Value, is: &dyn Fn(&str) -> bool) -> bool {
    match value {
        Value::String(s) => is(s),
        Value::Array(a) => a.iter().any(|v| any_text(v, is)),
        Value::Object(o) => o.values().any(|v| any_text(v, is)),
        _ => false,
    }
}

#[then(regex = r#"^no observation keeps the "cwd" or any other path$"#)]
fn keeps_no_path(w: &mut World) -> Result<(), String> {
    let found = observations(w)?;
    if found.is_empty() {
        return Err("no observation in the record".into());
    }
    match found.iter().find(|c| any_text(c, &|s| s.contains('/'))) {
        Some(c) => Err(format!("an observation keeps a path: {c}")),
        None => Ok(()),
    }
}

#[then(regex = r"^the record holds an end observation keeping its hook order$")]
fn holds_end(w: &mut World) -> Result<(), String> {
    let session = planned(w).session.clone();
    ordered(&observation(w, "SessionEnd", &session)?)
}

/// The fields an end observation holds: none of its hook input's but the
/// harness session, the rest ParleyInn's own.
const END_FIELDS: [&str; 5] = ["hook", "harness_session", "run", "offset", "hook_order"];

#[then(regex = r"^the record holds an end observation keeping no hook order$")]
fn holds_unordered_end(w: &mut World) -> Result<(), String> {
    let end = observation(w, "SessionEnd", RUN)?;
    match end.get("hook_order") {
        None => Ok(()),
        Some(_) => Err(format!("a hook order was taken: {end}")),
    }
}

#[then(regex = r"^that end observation orders nothing$")]
fn orders_nothing(w: &mut World) -> Result<(), String> {
    holds_unordered_end(w)
}

#[then(
    regex = r#"^the end observation keeps no field of the hook input but the harness session, never "reason", "cwd" or "prompt_id"$"#
)]
fn end_keeps_nothing(w: &mut World) -> Result<(), String> {
    let session = planned(w).session.clone();
    let end = observation(w, "SessionEnd", &session)?;
    let fields = end.as_object().ok_or("no object")?;
    if let Some(other) = fields.keys().find(|k| !END_FIELDS.contains(&k.as_str())) {
        return Err(format!("the end observation keeps {other}: {end}"));
    }
    // The recorded input's `reason`, `cwd` and `prompt_id`.
    let input = |s: &str| s == "clear" || s.contains("my_app") || s.starts_with("97bc976b");
    if any_text(&end, &input) {
        return Err(format!("the end observation keeps hook input: {end}"));
    }
    Ok(())
}

#[then(regex = r"^the record holds no end observation$")]
fn holds_no_end(w: &mut World) -> Result<(), String> {
    let session = planned(w).session.clone();
    let held = Store::open(&home(w)?.store())
        .map_err(err)?
        .hook_observations()
        .map_err(err)?;
    let ends = held
        .iter()
        .filter(|h| h.observation.hook == "SessionEnd" && h.observation.harness_session == session)
        .count();
    let recorded = observations(w)?
        .iter()
        .filter(|c| c["hook"] == "SessionEnd" && c["harness_session"] == session.as_str())
        .count();
    if ends + recorded != 0 {
        return Err(format!(
            "{ends} held and {recorded} recorded end observations"
        ));
    }
    Ok(())
}

/// The writers whose logs hold the tool call `id`.
fn writers_of(w: &World, id: &str) -> Result<BTreeSet<String>, String> {
    let store = Store::open(&home(w)?.store()).map_err(err)?;
    let mut found = BTreeSet::new();
    for writer in store.writers().map_err(err)? {
        for event in store.log(writer).map_err(err)? {
            if event.link.header.kind != EventKind::HookObservation
                && event.content.is_some_and(|c| c.to_string().contains(id))
            {
                found.insert(writer.to_string());
            }
        }
    }
    Ok(found)
}

#[then(
    regex = r"^it has no end observation, so REC-29 counts its runs' tool calls as between the matches$"
)]
fn counted_as_between(w: &mut World) -> Result<(), String> {
    tree_is(w, "\"unbound\"")?;
    let why = state(w)
        .make
        .as_ref()
        .map(|m| m.stderr.clone())
        .ok_or("make did not run")?;
    let (unended, ended) = (writers_of(w, "toolu_other")?, writers_of(w, "toolu_ended")?);
    if unended.is_empty() || ended.is_empty() {
        return Err("the record lacks a run's tool call".into());
    }
    let named = |set: &BTreeSet<String>| set.iter().any(|id| why.contains(id));
    if !named(&unended) || named(&ended) {
        return Err(format!(
            "make should name {unended:?} alone, not {ended:?}: {why}"
        ));
    }
    Ok(())
}

/// The fields a worktree match holds (REC-27, REC-28), with its harness
/// session, run, hook and place.
const MATCH_FIELDS: [&str; 13] = [
    "tool_use_id",
    "agent_id",
    "commit_id",
    "tree_id",
    "state",
    "side",
    "hook_order",
    "worktree_digest",
    "digest_key",
    "harness_session",
    "run",
    "hook",
    "offset",
];

/// The worktree match the record holds for the planned check's call.
fn the_match(w: &World) -> Result<Value, String> {
    let found: Vec<Value> = observations(w)?
        .into_iter()
        .filter(|c| c["tool_use_id"] == CHECK)
        .collect();
    match found.as_slice() {
        [one] => Ok(one.clone()),
        other => Err(format!("the matches: {other:?}")),
    }
}

#[then(
    regex = r"^the record holds a worktree match naming the subagent's run, keeping the worktree digest and its hook order$"
)]
fn holds_subagent_match(w: &mut World) -> Result<(), String> {
    let found = the_match(w)?;
    ordered(&found)?;
    let digest = digest_of(w, SESSION)?;
    if found["agent_id"] != AGENT || found["worktree_digest"] != digest.as_str() {
        return Err(format!(
            "want agent {AGENT} and the start's digest {digest}: {found}"
        ));
    }
    Ok(())
}

#[then(
    regex = r"^the worktree match keeps no field but REC-27's and REC-28's, with its harness session and run$"
)]
fn match_keeps_nothing_else(w: &mut World) -> Result<(), String> {
    let found = the_match(w)?;
    let fields = found.as_object().ok_or("no object")?;
    if let Some(other) = fields.keys().find(|k| !MATCH_FIELDS.contains(&k.as_str())) {
        return Err(format!("the match keeps {other}: {found}"));
    }
    if !found["run"].is_string() || found["harness_session"] != SESSION {
        return Err(format!("no harness session or run: {found}"));
    }
    Ok(())
}

/// The completion events the record holds.
fn completions(w: &World) -> Result<Vec<Value>, String> {
    Ok(events(w)?
        .into_iter()
        .filter(|(kind, ..)| *kind == EventKind::CompletionEvent)
        .map(|(.., c)| c)
        .collect())
}

#[then(
    regex = r"^the record holds a structural completion event naming the tool-use id the line's opening field names$"
)]
fn holds_completion(w: &mut World) -> Result<(), String> {
    let id = planned(w).named.clone();
    let found = completions(w)?;
    match found.as_slice() {
        [one] if one["tool_use_id"] == id.as_str() => Ok(()),
        other => Err(format!("want one completion of {id}: {other:?}")),
    }
}

#[then(regex = r"^the completion event keeps no text of the line$")]
fn completion_keeps_no_text(w: &mut World) -> Result<(), String> {
    let found = completions(w)?;
    let one = found.first().ok_or("no completion event")?;
    let fields: BTreeSet<&str> = one
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, _)| k.as_str())
        .collect();
    if fields != BTreeSet::from(["event", "tool_use_id"]) {
        return Err(format!("the completion event holds {one}"));
    }
    Ok(())
}

#[then(regex = r"^the record holds no completion event$")]
fn holds_no_completion(w: &mut World) -> Result<(), String> {
    // The transcript was read: its typed line is in the record.
    if events(w)?.is_empty() {
        return Err("ingest recorded nothing".into());
    }
    let found = completions(w)?;
    if found.is_empty() {
        return Ok(());
    }
    Err(format!("completion events: {found:?}"))
}

/// The events whose content names `text`.
fn naming(w: &World, text: &str) -> Result<Vec<Logged>, String> {
    Ok(events(w)?
        .into_iter()
        .filter(|(.., c)| c.to_string().contains(text))
        .collect())
}

#[then(regex = r"^nothing is recorded from the line's content beyond its own class$")]
fn only_the_line(w: &mut World) -> Result<(), String> {
    let id = planned(w).named.clone();
    match naming(w, &id)?.as_slice() {
        [(kind, ..)] if *kind != EventKind::CompletionEvent => Ok(()),
        other => Err(format!("want the line's own event only: {other:?}")),
    }
}

#[then(regex = r"^the line keeps the class PRV-08 gives it$")]
fn keeps_class(w: &mut World) -> Result<(), String> {
    let of = |text: &str| -> Result<(EventKind, String), String> {
        match naming(w, text)?.as_slice() {
            [(kind, class, _)] => Ok((*kind, class.clone())),
            other => Err(format!("{text}: {other:?}")),
        }
    };
    let (ordinary, opening) = (of("an ordinary prompt")?, of("toolu_typed")?);
    if ordinary != opening {
        return Err(format!(
            "the line is {opening:?}, an ordinary typed line {ordinary:?}"
        ));
    }
    Ok(())
}

#[then(regex = r#"^the line is kept whole, redacted, as untrusted "harness_text"$"#)]
fn kept_as_harness_text(w: &mut World) -> Result<(), String> {
    match naming(w, "UNREADABLE")?.as_slice() {
        [(_, class, content)] if class == "harness_text" => {
            let text = content.to_string();
            if text.contains(SECRET) || !text.contains(" end") {
                return Err(format!("not whole and redacted: {text}"));
            }
            Ok(())
        }
        other => Err(format!("want one harness_text event: {other:?}")),
    }
}

#[then(
    regex = r"^each hook handler wrote nothing on stdout or stderr and exited 0, so nothing reached the model$"
)]
fn hooks_silent(w: &mut World) -> Result<(), String> {
    let mine = planned(w).hooks.clone();
    let theirs: Vec<(Option<i32>, Vec<u8>, Vec<u8>)> = state(w)
        .hooks
        .iter()
        .map(|r| {
            (
                r.code,
                r.stdout.clone().into_bytes(),
                r.stderr.clone().into_bytes(),
            )
        })
        .collect();
    match mine
        .iter()
        .chain(&theirs)
        .find(|(code, out, errs)| *code != Some(0) || !out.is_empty() || !errs.is_empty())
    {
        Some(other) => Err(format!("a hook handler answered {other:?}")),
        None => Ok(()),
    }
}

/// Every counter an audit entry of the home feeds.
fn counters(w: &World) -> Result<Vec<String>, String> {
    Ok(Log::new(home(w)?.audit())
        .entries()
        .map_err(err)?
        .into_iter()
        .filter_map(|e| e.counter)
        .collect())
}

#[then(regex = r"^nothing is counted$")]
fn nothing_counted(w: &mut World) -> Result<(), String> {
    let found = counters(w)?;
    if found.is_empty() {
        return Ok(());
    }
    Err(format!("counted: {found:?}"))
}

#[then(regex = r"^only the redactions of its harness account identifiers are counted$")]
fn only_identifier_redactions(w: &mut World) -> Result<(), String> {
    let counted: Vec<_> = Log::new(home(w)?.audit())
        .entries()
        .map_err(err)?
        .into_iter()
        .filter(|e| e.counter.is_some())
        .collect();
    let rules = [
        redaction::account::ACCOUNT_EMAIL,
        redaction::account::ORGANIZATION_ID,
    ];
    let of = |rule: &str, detail: &str| detail == format!("redacted by rule {rule}");
    let only = counted.iter().all(|e| {
        e.counter.as_deref() == Some("redactions") && rules.iter().any(|r| of(r, &e.detail))
    });
    let each = rules
        .iter()
        .all(|r| counted.iter().any(|e| of(r, &e.detail)));
    if only && each {
        return Ok(());
    }
    Err(format!("counted: {counted:?}"))
}

/// Fails unless `counter` was fed exactly once, by an audit entry.
fn counted_once(w: &World, counter: &str) -> Result<(), String> {
    match counted(w, counter)? {
        1 => Ok(()),
        n => Err(format!("{counter} counted {n} times: {:?}", counters(w)?)),
    }
}

#[then(regex = r"^the failure is counted and audited$")]
fn failure_counted(w: &mut World) -> Result<(), String> {
    counted_once(w, "hook_panicked")
}

#[then(regex = r"^the missing hook order is counted and audited$")]
fn missing_order_counted(w: &mut World) -> Result<(), String> {
    counted_once(w, "hook_order_not_taken")
}

#[then(regex = r"^it is counted and audited as format drift$")]
fn drift_counted(w: &mut World) -> Result<(), String> {
    counted_once(w, "format_drift")
}

/// Whether a recording on a supported release shows that the empty answer
/// of a `SessionEnd` hook with exit 0 leaves no line: a harness session
/// resumed after it, whose transcript holds no line of that hook.
fn recordings_show_silence() -> Result<bool, String> {
    let root = testkit::repo_root().join("testdata/claude-code");
    for dir in recording::versions(&root)? {
        let manifest = recording::json(&dir.join("manifest.json"))?;
        let Some(path) = manifest["resume_after_end"]["transcript"].as_str() else {
            continue;
        };
        let lines = recording::lines(&dir.join(path))?;
        if lines
            .iter()
            .all(|l| l["attachment"]["hookEvent"] != "SessionEnd")
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[then(
    regex = r#"^"parinn install" writes no "SessionEnd" hook into the harness configuration until recordings on a supported Claude Code release show that its empty answer with exit 0 puts nothing where the model reads it, so a row that fires it runs its handler directly$"#
)]
fn install_waits_for_recordings(w: &mut World) -> Result<(), String> {
    run_core(w, &["install", "--scope", "user", "--yes"], None)?;
    let out = last_run(w)?;
    if !out.status.success() {
        return Err(format!(
            "install failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let settings = recording::json(&w.home.join(".claude/settings.json"))?;
    if settings["hooks"]["SessionStart"].is_null() {
        return Err(format!("install registered no hook: {settings}"));
    }
    if settings["hooks"]["SessionEnd"].is_null() || recordings_show_silence()? {
        return Ok(());
    }
    Err("install writes a SessionEnd hook no recording shows to be silent".into())
}
