//! The steps of ASM-23 (SRS §2.3), a contract test
//! (ENG-17) on what the recordings under `testdata/claude-code/` show of
//! a harness session's start and end hooks.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cucumber::{given, then, when};
use engineering::outcome;
use harness_contract::recording;
use harness_contract::snapshot;
use harness_contract::transcript_tree;
use harness_contract::{at, text};
use ingest::completion::Ending;
use serde_json::Value;

use crate::World;
use crate::assumptions::{Version, asm, each, keep_recording, none_unless, open_versions};

#[derive(Debug, Default)]
struct Recorded {
    /// Per version: each flow's hook inputs, in the order they fired.
    flows: BTreeMap<String, BTreeMap<String, Vec<Value>>>,
}

fn recorded(w: &mut World) -> &mut Recorded {
    w.section::<Recorded>()
}

// ASM-23.

#[given(regex = r#"^the recorded hook flows of Claude Code "([^"]+)"$"#)]
fn recorded_flows(w: &mut World, version: String) -> Result<(), String> {
    open_versions(w, &version)?;
    keep_recording(w, "hook flows", |v| {
        at(&v.manifest, "hook_flows")
            .and_then(Value::as_object)
            .is_some_and(|f| !f.is_empty())
    })
}

#[when(regex = r"^the hook inputs of each harness session are read in the order they fired$")]
fn read_in_order(w: &mut World) -> Result<(), String> {
    let mut flows = BTreeMap::new();
    for v in &asm(w).versions {
        let mut of_version = BTreeMap::new();
        for flow in v.manifest["hook_flows"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, _)| k)
        {
            of_version.insert(flow.clone(), recording::hook_inputs(&v.dir, flow)?);
        }
        flows.insert(v.name(), of_version);
    }
    recorded(w).flows = flows;
    Ok(())
}

/// Each harness session of a flow: its hook inputs in firing order.
fn by_session(inputs: &[Value]) -> BTreeMap<&str, Vec<&Value>> {
    let mut out: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
    for i in inputs {
        out.entry(text(i, "session_id")).or_default().push(i);
    }
    out
}

/// Every flow of every version, named.
fn every_flow(w: &mut World) -> Vec<(String, String, Vec<Value>)> {
    recorded(w)
        .flows
        .iter()
        .flat_map(|(v, f)| {
            f.iter()
                .map(move |(flow, i)| (v.clone(), flow.clone(), i.clone()))
        })
        .collect()
}

#[then(
    regex = r#"^no "PreToolUse" of a harness session comes before its "SessionStart", and none after its "SessionEnd"$"#
)]
fn calls_bracketed(w: &mut World) -> Result<(), String> {
    let mut problems = Vec::new();
    let mut calls = 0;
    for (version, flow, inputs) in every_flow(w) {
        for (session, inputs) in by_session(&inputs) {
            let (made, outside) = bracketed(&inputs);
            calls += made;
            problems.extend((0..outside).map(|_| {
                format!(
                    "{version} {flow}: a PreToolUse of {session} fired while it was not running"
                )
            }));
        }
    }
    problems.extend(none_unless(calls > 0, || "no PreToolUse recorded".into()));
    outcome(problems)
}

/// How many `PreToolUse` inputs a harness session's `inputs` hold, in
/// firing order, and how many fired while it was not between a start and
/// an end.
fn bracketed(inputs: &[&Value]) -> (usize, usize) {
    let mut open = false;
    let (mut calls, mut outside) = (0, 0);
    for i in inputs {
        match text(i, "hook_event_name") {
            "SessionStart" => open = true,
            "SessionEnd" => open = false,
            "PreToolUse" => {
                calls += 1;
                outside += usize::from(!open);
            }
            _ => {}
        }
    }
    (calls, outside)
}

#[then(
    regex = r#"^a "SessionEnd" with "reason" "clear" ends one harness session before the next one's "SessionStart"$"#
)]
fn clear_ends_first(w: &mut World) -> Result<(), String> {
    let mut problems = Vec::new();
    let mut clears = 0;
    for (version, flow, inputs) in every_flow(w) {
        for (i, end) in inputs.iter().enumerate() {
            if end["hook_event_name"] != "SessionEnd" || end["reason"] != "clear" {
                continue;
            }
            clears += 1;
            let next = inputs.get(i + 1);
            let follows = next.is_some_and(|n| {
                n["hook_event_name"] == "SessionStart"
                    && n["source"] == "clear"
                    && n["session_id"] != end["session_id"]
            });
            let earlier = inputs[..i]
                .iter()
                .any(|e| e["session_id"] == *next.map_or(&Value::Null, |n| &n["session_id"]));
            if !follows || earlier {
                problems.push(format!(
                    "{version} {flow}: the SessionEnd of a clear is not followed by another harness session's start: {next:?}"
                ));
            }
        }
    }
    problems.extend(none_unless(clears > 0, || "no clear recorded".into()));
    outcome(problems)
}

#[then(
    regex = r#"^a resumed harness session records "SessionStart" again before its first "PreToolUse", and each later end of it records "SessionEnd" again$"#
)]
fn resume_starts_and_ends(w: &mut World) -> Result<(), String> {
    let mut problems = Vec::new();
    let mut resumes = 0;
    for (version, flow, inputs) in every_flow(w) {
        for (session, inputs) in by_session(&inputs) {
            // Each run of the harness session: from a start other than a
            // compaction's to the next such start.
            let starts: Vec<usize> = inputs
                .iter()
                .enumerate()
                .filter(|(_, i)| i["hook_event_name"] == "SessionStart" && i["source"] != "compact")
                .map(|(n, _)| n)
                .collect();
            if !inputs.iter().any(|i| i["source"] == "resume") {
                continue;
            }
            resumes += 1;
            let first_call = inputs
                .iter()
                .position(|i| i["hook_event_name"] == "PreToolUse");
            if first_call.is_some_and(|c| starts.first().is_none_or(|s| *s > c)) {
                problems.push(format!(
                    "{version} {flow}: {session} made a call before its SessionStart"
                ));
            }
            for (n, start) in starts.iter().enumerate() {
                let until = starts.get(n + 1).copied().unwrap_or(inputs.len());
                if inputs[*start..until]
                    .last()
                    .is_none_or(|i| i["hook_event_name"] != "SessionEnd")
                {
                    problems.push(format!(
                        "{version} {flow}: a run of {session} recorded no SessionEnd at its end"
                    ));
                }
            }
        }
    }
    problems.extend(none_unless(resumes > 0, || "no resume recorded".into()));
    outcome(problems)
}

/// The lines of the transcript at `path`, and the index of its
/// background-end line naming the call `id`.
fn end_line(path: &Path, id: &str) -> Result<Option<usize>, String> {
    Ok(recording::lines(path)?
        .iter()
        .position(|l| Ending::of(l) == Some(Ending::Ended(id.to_owned()))))
}

/// The main transcript a hook input of `v` names.
fn transcript_of(v: &Version, input: &Value) -> PathBuf {
    let dir = transcript_tree::transcript_dir(input);
    v.dir
        .join(
            at(&v.manifest, "projects")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        )
        .join(dir)
        .join(format!("{}.jsonl", text(input, "session_id")))
}

#[then(
    regex = r#"^a recorded call run in the background either ends before its harness session's "SessionEnd" or is named as outliving it$"#
)]
fn background_calls_end_first(w: &mut World) -> Result<(), String> {
    let flows = recorded(w).flows.clone();
    let mut problems = Vec::new();
    let mut checked = 0;
    for v in &asm(w).versions {
        for (flow, inputs) in flows.get(&v.name()).into_iter().flatten() {
            let calls = inputs.iter().filter(|i| {
                i["hook_event_name"] == "PreToolUse" && i["tool_input"]["run_in_background"] == true
            });
            for call in calls {
                let session = &call["session_id"];
                // A recording that ends before its harness session does
                // says nothing of what outlives it.
                let Some(end) = inputs.iter().position(|i| {
                    i["hook_event_name"] == "SessionEnd" && &i["session_id"] == session
                }) else {
                    continue;
                };
                checked += 1;
                let id = text(call, "tool_use_id");
                let transcript = transcript_of(v, call);
                let file = transcript
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                // The transcript's size as the SessionEnd hook fired.
                let snap = recording::files(&v.dir.join("hooks").join(flow), ".snap")?;
                let snap = snap
                    .get(end)
                    .ok_or_else(|| format!("{flow}: no snapshot at its SessionEnd"))?;
                let body = std::fs::read_to_string(snap).map_err(|e| e.to_string())?;
                let at_end = snapshot::parse(&body)?
                    .get(&file)
                    .map(|c| c.lines)
                    .ok_or_else(|| format!("{flow}: its snapshot lacks {file}"))?;
                let ended = end_line(&transcript, id)?;
                if ended.is_none_or(|l| l >= at_end) {
                    problems.push(format!(
                        "{} {flow}: the background call {id} had not ended at SessionEnd ({ended:?} of {at_end} lines), and no recording names it as outliving it",
                        v.name()
                    ));
                }
            }
        }
    }
    problems.extend(none_unless(checked > 0, || {
        "no background call of an ended harness session recorded".into()
    }));
    outcome(problems)
}

#[then(
    regex = r#"^no line the model reads after a "SessionEnd" hook that wrote nothing and exited 0 carries anything of that hook$"#
)]
fn nothing_read_of_session_end(w: &mut World) -> Result<(), String> {
    keep_recording(w, "a resume after a silent SessionEnd", |v| {
        at(&v.manifest, "resume_after_end").is_some()
    })?;
    each(w, |v| {
        // The transcript of the harness session, its first SessionEnd
        // hook run by a handler that writes nothing (record/snap.sh), and
        // the resume after it.
        let lines = recording::lines(&v.path("resume_after_end.transcript")?)?;
        let empty = v.path("tool_hooks.empty.hooks")?;
        let snaps = recording::files(
            &v.dir
                .join("hooks")
                .join(empty.file_name().unwrap_or_default()),
            ".snap",
        )?;
        let snap = snaps
            .iter()
            .find(|p| p.to_string_lossy().ends_with("SessionEnd.snap"))
            .ok_or("no snapshot at the SessionEnd")?;
        let body = std::fs::read_to_string(snap).map_err(|e| e.to_string())?;
        let ended = snapshot::parse(&body)?
            .values()
            .map(|c| c.lines)
            .next()
            .ok_or("an empty snapshot")?;
        let mut problems = none_unless(ended < lines.len(), || {
            "no line follows the SessionEnd".into()
        });
        for line in &lines {
            if at(line, "attachment.hookEvent").is_some_and(|e| e == "SessionEnd") {
                problems.push(format!("a SessionEnd hook left a line: {line}"));
            }
        }
        let after = &lines[ended.min(lines.len())..];
        let read = after
            .iter()
            .filter(|l| ["user", "assistant", "attachment"].contains(&text(l, "type")));
        for line in read {
            if line.to_string().contains("SessionEnd") {
                problems.push(format!("a line the model reads names SessionEnd: {line}"));
            }
        }
        // The model did say what it got: the resume's own nonce.
        let nonces = v.manifest["resume_after_end"]["nonces"]["SessionStart"].clone();
        let resumed = nonces
            .as_array()
            .and_then(|n| n.last())
            .and_then(Value::as_str);
        let quoted = resumed.is_some_and(|n| {
            after
                .iter()
                .any(|l| l["type"] == "assistant" && l.to_string().contains(n))
        });
        problems.extend(none_unless(quoted, || {
            "the model quoted nothing it received on resume, so its silence on SessionEnd proves nothing".into()
        }));
        Ok(problems)
    })
}
