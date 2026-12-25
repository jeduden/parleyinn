//! The steps of ASM-23, ASM-24 and ASM-25 (SRS §2.3), contract tests
//! (ENG-17) on what the recordings under `testdata/claude-code/` show of
//! a harness session's start and end hooks, its `Agent` tool results and
//! its background-end lines.

use std::collections::{BTreeMap, BTreeSet};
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

/// The harness session ASM-24 reads, the main transcript's and its
/// subagents' lines by agent id, of one version.
#[derive(Debug, Default)]
struct SubagentSession {
    inputs: Vec<Value>,
    main: Vec<Value>,
    agents: BTreeMap<String, Vec<Value>>,
}

#[derive(Debug, Default)]
struct Recorded {
    /// Per version: each flow's hook inputs, in the order they fired.
    flows: BTreeMap<String, BTreeMap<String, Vec<Value>>>,
    /// Per version: ASM-24's harness session.
    sessions: BTreeMap<String, SubagentSession>,
    /// Per version: the `-w-bg` transcripts' lines.
    background: BTreeMap<String, Vec<Value>>,
}

fn recorded(w: &mut World) -> &mut Recorded {
    w.section::<Recorded>()
}

/// The content blocks of a transcript line.
fn blocks(line: &Value) -> impl Iterator<Item = &Value> {
    at(line, "message.content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// Each tool call of `lines`: its tool-use id and its `tool_use` block.
fn tool_uses(lines: &[Value]) -> BTreeMap<String, Value> {
    lines
        .iter()
        .flat_map(blocks)
        .filter(|b| text(b, "type") == "tool_use")
        .map(|b| (text(b, "id").to_owned(), b.clone()))
        .collect()
}

/// The line holding the tool result of the call `id`, with its index.
fn result_of<'a>(lines: &'a [Value], id: &str) -> Option<(usize, &'a Value)> {
    lines.iter().enumerate().find(|(_, l)| {
        blocks(l).any(|b| text(b, "type") == "tool_result" && text(b, "tool_use_id") == id)
    })
}

/// Whether the tool result line `line` names the subagent `agent`.
fn names_agent(line: &Value, agent: &str) -> bool {
    ["agentId", "resumedAgentId", "revivedAgentId"]
        .iter()
        .any(|k| line["toolUseResult"][k] == agent)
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

// ASM-24.

#[given(
    regex = r#"^the recorded harness session "([^"]+)" of Claude Code "([^"]+)" with its transcripts$"#
)]
fn recorded_session(w: &mut World, flow: String, version: String) -> Result<(), String> {
    open_versions(w, &version)?;
    keep_recording(w, &flow, |v| {
        at(&v.manifest, "hook_flows").is_some_and(|f| f.get(&flow).is_some())
    })?;
    asm(w).flow = flow;
    Ok(())
}

#[when(regex = r"^its hook inputs and transcript lines are read$")]
fn read_session(w: &mut World) -> Result<(), String> {
    let flow = asm(w).flow.clone();
    let mut sessions = BTreeMap::new();
    for v in &asm(w).versions {
        let inputs = recording::hook_inputs(&v.dir, &flow)?;
        let first = inputs.first().ok_or("no hook input")?;
        let id = text(first, "session_id").to_owned();
        let tree = transcript_tree::walk(&v.dir.join("transcripts/projects"))?;
        let main = tree
            .harness_sessions
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| format!("no transcript of {id}"))?;
        let mut agents = BTreeMap::new();
        for sub in tree.subagents.iter().filter(|s| s.harness_session == id) {
            agents.insert(sub.agent.clone(), recording::lines(&sub.transcript)?);
        }
        sessions.insert(
            v.name(),
            SubagentSession {
                inputs,
                main: recording::lines(&main.transcript)?,
                agents,
            },
        );
    }
    recorded(w).sessions = sessions;
    Ok(())
}

/// Runs `check` on each version's harness session.
fn each_session(
    w: &mut World,
    check: impl Fn(&SubagentSession) -> Vec<String>,
) -> Result<(), String> {
    let sessions = &recorded(w).sessions;
    let mut problems = none_unless(!sessions.is_empty(), || "no harness session read".into());
    for (version, s) in sessions {
        problems.extend(check(s).into_iter().map(|p| format!("{version}: {p}")));
    }
    outcome(problems)
}

/// The `Agent` calls of the main run: their tool-use ids and the agent id
/// each result names.
fn agent_calls(s: &SubagentSession) -> Vec<(String, String)> {
    tool_uses(&s.main)
        .into_iter()
        .filter(|(_, b)| b["name"] == "Agent")
        .map(|(id, _)| {
            let agent = result_of(&s.main, &id)
                .map(|(_, l)| text(l, "toolUseResult.agentId").to_owned())
                .unwrap_or_default();
            (id, agent)
        })
        .collect()
}

#[then(
    regex = r#"^the parent's "Agent" tool result names "toolUseResult\.agentId", which each line of the subagent's transcript carries$"#
)]
fn result_names_agent(w: &mut World) -> Result<(), String> {
    each_session(w, |s| {
        let calls = agent_calls(s);
        let mut problems = none_unless(!calls.is_empty(), || "no Agent call".into());
        for (call, agent) in calls {
            let Some(lines) = s.agents.get(&agent) else {
                problems.push(format!("the result of {call} names no subagent: {agent:?}"));
                continue;
            };
            problems.extend(none_unless(!lines.is_empty(), || "no subagent line".into()));
            problems.extend(
                lines
                    .iter()
                    .filter(|l| l["agentId"] != agent.as_str())
                    .map(|l| format!("a line of {agent}'s transcript does not carry it: {l}")),
            );
        }
        problems
    })
}

/// The tool hook inputs of `s`, each with the agent whose transcript holds
/// its call, none for the main run's.
fn tool_inputs(s: &SubagentSession) -> Vec<(usize, &Value, Option<Option<&str>>)> {
    let main = tool_uses(&s.main);
    let subs: Vec<(&str, BTreeMap<String, Value>)> = s
        .agents
        .iter()
        .map(|(a, l)| (a.as_str(), tool_uses(l)))
        .collect();
    s.inputs
        .iter()
        .enumerate()
        .filter(|(_, i)| !text(i, "tool_use_id").is_empty())
        .map(|(n, i)| {
            let id = text(i, "tool_use_id");
            let owner = subs
                .iter()
                .find(|(_, c)| c.contains_key(id))
                .map(|(a, _)| Some(*a))
                .or_else(|| main.contains_key(id).then_some(None));
            (n, i, owner)
        })
        .collect()
}

#[then(
    regex = r#"^every hook input of the subagent's tool calls carries its "agent_id", and no hook input of the main run's does$"#
)]
fn agent_id_on_inputs(w: &mut World) -> Result<(), String> {
    each_session(w, |s| {
        let inputs = tool_inputs(s);
        let sub = inputs
            .iter()
            .filter(|(.., o)| matches!(o, Some(Some(_))))
            .count();
        let mut problems = none_unless(sub > 0 && sub < inputs.len(), || {
            "the recording lacks a subagent's or the main run's tool call".into()
        });
        for (_, i, owner) in inputs {
            let carried = i.get("agent_id").and_then(Value::as_str);
            if owner != Some(carried) {
                problems.push(format!(
                    "a hook input of {} carries agent_id {carried:?}, its call is of {owner:?}",
                    text(i, "tool_use_id")
                ));
            }
        }
        problems
    })
}

#[then(
    regex = r#"^each of the subagent's tool calls fires after the parent's "PreToolUse" of "Agent", and each one not run in the background is answered before the parent's "PostToolUse" of "Agent"$"#
)]
fn calls_between(w: &mut World) -> Result<(), String> {
    each_session(w, |s| {
        let position = |event: &str, id: &str| {
            s.inputs
                .iter()
                .position(|i| i["hook_event_name"] == event && i["tool_use_id"] == id)
        };
        let mut problems = Vec::new();
        let mut checked = 0;
        for (call, agent) in agent_calls(s) {
            let (Some(pre), Some(post)) = (
                position("PreToolUse", &call),
                position("PostToolUse", &call),
            ) else {
                problems.push(format!("the Agent call {call} lacks a hook input"));
                continue;
            };
            let own = s.inputs.iter().filter(|i| {
                i["agent_id"] == agent.as_str() && i["hook_event_name"] == "PreToolUse"
            });
            for i in own {
                checked += 1;
                let id = text(i, "tool_use_id");
                let fired = position("PreToolUse", id);
                if fired.is_none_or(|f| f <= pre) {
                    problems.push(format!("{id} fired before the Agent call's PreToolUse"));
                }
                let answered = position("PostToolUse", id);
                if i["tool_input"]["run_in_background"] != true
                    && answered.is_none_or(|a| a >= post)
                {
                    problems.push(format!("{id} was not answered before the Agent call"));
                }
            }
        }
        problems.extend(none_unless(checked > 0, || "no subagent call".into()));
        problems
    })
}

/// A subagent's transcript: its agent id, the tool-use id of the `Agent`
/// call its `.meta.json` names, and its lines.
#[derive(Debug)]
struct Subagent {
    agent: String,
    call: String,
    lines: Vec<Value>,
}

/// A harness session's transcript lines and its subagents'.
type Recording = (Vec<Value>, Vec<Subagent>);

/// Every harness session transcript of `v` with its subagents'.
fn transcripts(v: &Version) -> Result<Vec<Recording>, String> {
    let tree = transcript_tree::walk(&v.dir.join("transcripts/projects"))?;
    tree.harness_sessions
        .iter()
        .map(|s| {
            let agents = tree
                .subagents
                .iter()
                .filter(|a| a.harness_session == s.id)
                .map(|a| {
                    let meta = recording::json(&a.transcript.with_extension("meta.json"))?;
                    Ok(Subagent {
                        agent: a.agent.clone(),
                        call: text(&meta, "toolUseId").to_owned(),
                        lines: recording::lines(&a.transcript)?,
                    })
                })
                .collect::<Result<_, String>>()?;
            Ok((recording::lines(&s.transcript)?, agents))
        })
        .collect()
}

#[then(
    regex = r#"^a recorded background "Agent" call's tool result says "isAsync" and "status" "([^"]+)"$"#
)]
fn background_result_async(w: &mut World, status: String) -> Result<(), String> {
    let mut problems = Vec::new();
    let mut checked = 0;
    for v in &asm(w).versions {
        for (main, _) in transcripts(v)? {
            for (id, call) in tool_uses(&main) {
                if call["name"] != "Agent" || call["input"]["run_in_background"] != true {
                    continue;
                }
                checked += 1;
                let said = result_of(&main, &id).is_some_and(|(_, l)| {
                    let result = &l["toolUseResult"];
                    result["isAsync"] == true && result["status"] == status.as_str()
                });
                problems.extend(none_unless(said, || {
                    format!(
                        "{}: the result of {id} does not say isAsync and {status:?}",
                        v.name()
                    )
                }));
            }
        }
    }
    problems.extend(none_unless(checked > 0, || {
        "no background Agent call recorded".into()
    }));
    outcome(problems)
}

#[then(
    regex = r#"^a recorded foreground "Agent" call's tool result says "status" "([^"]+)" and no "isAsync", or is an error that says neither$"#
)]
fn foreground_result_status(w: &mut World, status: String) -> Result<(), String> {
    let mut problems = Vec::new();
    let mut completed = 0;
    for v in &asm(w).versions {
        for (main, _) in transcripts(v)? {
            for (id, call) in tool_uses(&main) {
                if call["name"] != "Agent" || call["input"]["run_in_background"] == true {
                    continue;
                }
                let Some((_, line)) = result_of(&main, &id) else {
                    problems.push(format!("{}: no result of {id}", v.name()));
                    continue;
                };
                let result = &line["toolUseResult"];
                let failed = blocks(line).any(|b| b["is_error"] == true);
                let said = match failed {
                    true => result.get("status").is_none(),
                    false => result["status"] == status.as_str(),
                };
                completed += usize::from(!failed && said);
                problems.extend(none_unless(said && result.get("isAsync").is_none(), || {
                    format!(
                        "{}: the result of {id} does not say {status:?} alone",
                        v.name()
                    )
                }));
            }
        }
    }
    problems.extend(none_unless(completed > 0, || {
        format!("no foreground Agent call says {status:?}")
    }));
    outcome(problems)
}

/// Problems with the lines the foreground subagent `agent`, of the `Agent`
/// call `call`, wrote after that call's result: each needs a later tool
/// call, whose result names `agent` again, made no later than the line.
fn lines_after(main: &[Value], call: &str, agent: &str, lines: &[Value]) -> Vec<String> {
    let Some((answered, result)) = result_of(main, call) else {
        return vec![format!("the Agent call {call} has no result")];
    };
    let until = text(result, "timestamp").to_owned();
    let claimed = tool_uses(&main[answered + 1..])
        .into_keys()
        .filter(|id| result_of(main, id).is_some_and(|(_, l)| names_agent(l, agent)))
        .filter_map(|id| {
            main.iter()
                .find(|l| blocks(l).any(|b| b["id"] == id.as_str()))
                .map(|l| text(l, "timestamp").to_owned())
        })
        .min();
    lines
        .iter()
        .map(|l| text(l, "timestamp"))
        .filter(|t| !t.is_empty() && *t > until.as_str())
        .filter(|t| claimed.as_deref().is_none_or(|c| *t < c))
        .map(|t| format!("{agent} wrote a line at {t} with no tool result naming it again"))
        .collect()
}

#[then(
    regex = r"^a continued subagent writes no line after its parent's tool result unless another tool result names its agent id again$"
)]
fn no_line_after_result(w: &mut World) -> Result<(), String> {
    open_versions(w, "supported")?;
    let mut problems = Vec::new();
    let (mut checked, mut continued) = (0, 0);
    for v in &asm(w).versions {
        for (main, agents) in transcripts(v)? {
            for sub in agents {
                let Some((_, result)) = result_of(&main, &sub.call) else {
                    problems.push(format!("{}: no result of {}", v.name(), sub.call));
                    continue;
                };
                // A background subagent's call is answered at its launch.
                if result["toolUseResult"]["isAsync"] == true {
                    continue;
                }
                checked += 1;
                continued += usize::from(
                    sub.lines
                        .iter()
                        .any(|l| text(l, "timestamp") > text(result, "timestamp")),
                );
                problems.extend(
                    lines_after(&main, &sub.call, &sub.agent, &sub.lines)
                        .into_iter()
                        .map(|p| format!("{}: {p}", v.name())),
                );
            }
        }
    }
    problems.extend(none_unless(checked > 0 && continued > 0, || {
        format!("{checked} foreground subagents, {continued} continued")
    }));
    outcome(problems)
}

#[then(
    regex = r#"^in the recorded harness session "subagent-continue" of Claude Code 2\.1\.337, the "SendMessage" tool result names the subagent by one of "resumedAgentId" and "revivedAgentId" \(it names it by both\), not "toolUseResult\.agentId", the subagent writes lines after its parent's "Agent" tool result, and its end is a background-end line whose task id is its agent id and whose tool-use id is the "SendMessage" call's$"#
)]
fn continued_subagent(w: &mut World) -> Result<(), String> {
    open_versions(w, "supported")?;
    keep_recording(w, "subagent-continue in 2.1.337", |v| v.name() == "2.1.337")?;
    each(w, |v| {
        let main = recording::lines(&v.path("subagents.continued.parent_transcript")?)?;
        let sub = recording::lines(&v.path("subagents.continued.subagent_transcript")?)?;
        let calls = tool_uses(&main);
        let find = |name: &str| {
            calls
                .iter()
                .find(|(_, b)| b["name"] == name)
                .map(|(id, _)| id.as_str())
                .ok_or_else(|| format!("no {name} call"))
        };
        let (agent_call, send) = (find("Agent")?, find("SendMessage")?);
        let (_, agent_result) = result_of(&main, agent_call).ok_or("no Agent result")?;
        let (_, send_result) = result_of(&main, send).ok_or("no SendMessage result")?;
        let agent = text(agent_result, "toolUseResult.agentId").to_owned();
        let named = &send_result["toolUseResult"];
        let mut problems = none_unless(
            !agent.is_empty()
                && named["resumedAgentId"] == agent.as_str()
                && named["revivedAgentId"] == agent.as_str()
                && named.get("agentId").is_none(),
            || format!("the SendMessage result names {named}, not {agent} by both"),
        );
        problems.extend(none_unless(
            sub.iter()
                .any(|l| text(l, "timestamp") > text(agent_result, "timestamp")),
            || "the subagent wrote no line after the Agent result".into(),
        ));
        let ends: Vec<&Value> = main
            .iter()
            .filter(|l| Ending::of(l) == Some(Ending::Ended(send.to_owned())))
            .collect();
        let opening = format!(
            "<task-notification>\n<task-id>{agent}</task-id>\n<tool-use-id>{send}</tool-use-id>\n"
        );
        problems.extend(none_unless(
            matches!(ends.as_slice(), [end] if text(end, "message.content").starts_with(&opening)),
            || format!("no one background-end line opens with {opening:?}: {ends:?}"),
        ));
        Ok(problems)
    })
}

#[then(
    regex = r#"^the message that "SendMessage" call sends reaches the subagent's transcript as a "user" line with "origin\.kind" "([^"]+)"$"#
)]
fn sent_message_line(w: &mut World, kind: String) -> Result<(), String> {
    open_versions(w, "supported")?;
    keep_recording(w, "subagent-continue in 2.1.337", |v| v.name() == "2.1.337")?;
    each(w, |v| {
        let main = recording::lines(&v.path("subagents.continued.parent_transcript")?)?;
        let sub = recording::lines(&v.path("subagents.continued.subagent_transcript")?)?;
        // An "api-request-blob" line holds a copy of the call.
        let sends: Vec<(&Value, &Value)> = main
            .iter()
            .filter(|l| l["type"] == "assistant")
            .flat_map(|l| blocks(l).map(move |b| (l, b)))
            .filter(|(_, b)| b["type"] == "tool_use" && b["name"] == "SendMessage")
            .collect();
        let [(call, send)] = sends.as_slice() else {
            return Err(format!("{} SendMessage calls, not one", sends.len()));
        };
        let message = text(send, "input.message");
        let reached = sub.iter().any(|l| {
            l["type"] == "user"
                && text(l, "origin.kind") == kind
                && text(l, "timestamp") > text(call, "timestamp")
                && content(l).contains(message)
        });
        Ok(none_unless(!message.is_empty() && reached, || {
            format!("no user line of {kind:?} after the call holds {message:?}")
        }))
    })
}

// ASM-25.

#[given(regex = r#"^the recorded transcripts "([^"]+)" of Claude Code "([^"]+)"$"#)]
fn background_transcripts(w: &mut World, dir: String, version: String) -> Result<(), String> {
    open_versions(w, &version)?;
    keep_recording(w, &dir, |v| {
        v.dir.join("transcripts/projects").join(&dir).is_dir()
    })?;
    for v in &mut asm(w).versions {
        v.transcripts = recording::files(&v.dir.join("transcripts/projects").join(&dir), ".jsonl")?;
    }
    Ok(())
}

#[when(regex = r"^their lines are read$")]
fn background_lines(w: &mut World) -> Result<(), String> {
    let mut lines = BTreeMap::new();
    for v in &mut asm(w).versions {
        v.read_transcripts()?;
        lines.insert(v.name(), v.lines.clone());
    }
    recorded(w).background = lines;
    Ok(())
}

/// The string content of a `user` or `queue-operation` line.
fn content(line: &Value) -> &str {
    line.get("content")
        .or_else(|| at(line, "message.content"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// The `user` lines whose text opens as a background-end line's content
/// does: found by their content alone, so that their marks are checked.
fn notifications(lines: &[Value]) -> Vec<&Value> {
    lines
        .iter()
        .filter(|l| l["type"] == "user" && content(l).starts_with("<task-notification>"))
        .collect()
}

/// The text of the field `tag` opening `rest`, and what follows its line.
fn field<'a>(rest: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    let rest = rest.strip_prefix(&format!("<{tag}>"))?;
    let (value, after) = rest.split_once(&format!("</{tag}>\n"))?;
    (!value.is_empty()).then_some((value, after))
}

fn each_background(w: &mut World, check: impl Fn(&[Value]) -> Vec<String>) -> Result<(), String> {
    let background = &recorded(w).background;
    let mut problems = none_unless(!background.is_empty(), || "no transcript read".into());
    for (version, lines) in background {
        problems.extend(check(lines).into_iter().map(|p| format!("{version}: {p}")));
    }
    outcome(problems)
}

#[then(
    regex = r#"^each background-end line carries "promptSource" "system" and "origin\.kind" "task-notification", and its content opens with "<task-id>" and "<tool-use-id>" before the model-written summary$"#
)]
fn background_end_shape(w: &mut World) -> Result<(), String> {
    each_background(w, |lines| {
        let ends = notifications(lines);
        let mut problems = none_unless(!ends.is_empty(), || "no background-end line".into());
        for l in lines
            .iter()
            .filter(|l| l["origin"]["kind"] == "task-notification")
        {
            problems.extend(none_unless(ends.contains(&l), || {
                format!("a task-notification line opens otherwise: {l}")
            }));
        }
        for l in ends {
            let marked =
                l["promptSource"] == "system" && l["origin"]["kind"] == "task-notification";
            let opened = content(l)
                .strip_prefix("<task-notification>\n")
                .and_then(|r| field(r, "task-id"))
                .and_then(|(_, r)| field(r, "tool-use-id"))
                .is_some_and(|(_, after)| {
                    after.contains("<summary>") || after.contains("<result>")
                });
            if !marked || !opened {
                problems.push(format!(
                    "a background-end line is marked or opens otherwise: {l}"
                ));
            }
        }
        problems
    })
}

#[then(regex = r#"^no typed or SDK prompt line carries an "origin" field$"#)]
fn prompts_without_origin(w: &mut World) -> Result<(), String> {
    each_background(w, |lines| {
        let prompts: Vec<&Value> = lines
            .iter()
            .filter(|l| l["promptSource"] == "typed" || l["promptSource"] == "sdk")
            .collect();
        let mut problems = none_unless(!prompts.is_empty(), || "no prompt line".into());
        problems.extend(
            prompts
                .iter()
                .filter(|l| l.get("origin").is_some())
                .map(|l| format!("a prompt line carries origin: {l}")),
        );
        problems
    })
}

#[then(
    regex = r#"^a "queue-operation" "enqueue" line carries a typed prompt in the same shape as a background-end line's content, so it cannot tell them apart$"#
)]
fn enqueue_shapes_alike(w: &mut World) -> Result<(), String> {
    each_background(w, |lines| {
        let shape = |l: &Value| -> BTreeSet<String> {
            l.as_object()
                .into_iter()
                .flatten()
                .map(|(k, _)| k.clone())
                .collect()
        };
        let enqueued: Vec<&Value> = lines
            .iter()
            .filter(|l| l["type"] == "queue-operation" && l["operation"] == "enqueue")
            .collect();
        let prompts: BTreeSet<&str> = lines
            .iter()
            .filter(|l| l["promptSource"] == "typed" || l["promptSource"] == "sdk")
            .map(content)
            .collect();
        let ends: BTreeSet<&str> = notifications(lines).into_iter().map(content).collect();
        let prompt = enqueued.iter().find(|l| prompts.contains(content(l)));
        let end = enqueued.iter().find(|l| ends.contains(content(l)));
        match (prompt, end) {
            (Some(p), Some(e)) => none_unless(shape(p) == shape(e), || {
                format!(
                    "the enqueue lines differ in shape: {:?}, {:?}",
                    shape(p),
                    shape(e)
                )
            }),
            _ => vec![format!(
                "no enqueue of both a prompt and a background end: {}, {}",
                prompt.is_some(),
                end.is_some()
            )],
        }
    })
}

#[then(
    regex = r#"^the recordings hold a background-end line only for a background "Agent" call, none yet for a background "Bash" call$"#
)]
fn only_agent_calls_end(w: &mut World) -> Result<(), String> {
    each_background(w, |lines| {
        let calls = tool_uses(lines);
        let ends = notifications(lines);
        let mut problems = none_unless(!ends.is_empty(), || "no background-end line".into());
        for l in ends {
            let id = match Ending::of(l) {
                Some(Ending::Ended(id)) => id,
                other => {
                    problems.push(format!("ingest reads no end of the line: {other:?}"));
                    continue;
                }
            };
            let call = calls.get(&id);
            let agent = call
                .is_some_and(|c| c["name"] == "Agent" && c["input"]["run_in_background"] == true);
            if !agent {
                problems.push(format!("a background-end line ends {call:?}"));
            }
        }
        problems
    })
}
