//! The steps of ASM-24 (SRS §2.3), contract tests (ENG-17) on what the
//! recordings under `testdata/claude-code/` show of a subagent: its
//! `Agent` call, that call's tool result and the lines around both.

use std::collections::BTreeMap;

use cucumber::{given, then, when};
use engineering::outcome;
use harness_contract::recording;
use harness_contract::transcript_tree;
use harness_contract::{at, text};
use ingest::completion::Ending;
use serde_json::Value;

use crate::World;
use crate::assumptions::{Version, asm, each, keep_recording, none_unless, open_versions};
use crate::assumptions_recorded::{blocks, content, tool_uses};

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
    /// Per version: ASM-24's harness session.
    sessions: BTreeMap<String, SubagentSession>,
}

fn recorded(w: &mut World) -> &mut Recorded {
    w.section::<Recorded>()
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
