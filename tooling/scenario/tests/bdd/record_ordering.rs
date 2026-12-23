//! The steps of REC-29: another run's tool call counts as between a
//! planned check's worktree matches unless the record's structure orders
//! it. Each row runs the check's hooks in the order a harness would fire
//! them beside what it names, writes the transcripts in Claude Code's
//! recorded shapes, and has the built core `make` the receipt. Other
//! runs' transcript timestamps are set against the expected answer: a
//! call that must bind is stamped within the check's, and one that must
//! not is stamped long before it. The fixture is `record_fixture`'s.

use std::fs;

use audit::log::Log;
use cucumber::{given, then, when};
use serde_json::{Value, json};

use crate::World;
use crate::record::{home, set_env};
use crate::record_fixture::*;

/// The tool-use id of the call whose run blocks the check, or of the
/// other run's call that must not.
const THEIRS: &str = "toolu_other";
/// A second subagent's agent id.
const SIBLING: &str = "b2222222222222222";

/// What a row left for the `Then` steps.
#[derive(Debug, Default)]
struct Ordering {
    /// A tool-use id in each writer the report may name.
    other: &'static str,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[given(
    regex = r#"^a run on a git worktree whose planned check's "Bash" tool call has one worktree match "matches" before and one after, for the commit and its tree$"#
)]
fn a_checked_run(w: &mut World) -> Result<(), String> {
    setup(w)?;
    let repo = state(w).repo.clone();
    start_session(w, SESSION, &repo, "startup", true)
}

/// The check's `Bash` call in the run of `agent`, the main run with none:
/// its line, its two hooks and its result, with `during` between them.
fn check(
    w: &mut World,
    agent: Option<&str>,
    during: impl FnOnce(&mut World) -> Result<(), String>,
) -> Result<(), String> {
    let command = state(w).planned.clone();
    let (call, result) = bash_lines(w, SESSION, agent, CHECK, &command, AT_CHECK)?;
    append(w, SESSION, agent, &call)?;
    let input = |event| call_input(event, SESSION, CHECK, &command, agent, false);
    hook(w, "PreToolUse", &input("PreToolUse"))?;
    during(w)?;
    hook(w, "PostToolUse", &input("PostToolUse"))?;
    append(w, SESSION, agent, &result)
}

fn plain_check(w: &mut World) -> Result<(), String> {
    check(w, None, |_| Ok(()))
}

/// Starts the other harness session in the check's worktree.
fn other_here(w: &mut World, source: &str) -> Result<(), String> {
    let repo = state(w).repo.clone();
    start_session(w, OTHER, &repo, source, false)
}

/// Starts the other harness session in another worktree.
fn other_elsewhere(w: &mut World) -> Result<(), String> {
    let elsewhere = w.home.join("w/elsewhere");
    if !elsewhere.exists() {
        clone(w, &elsewhere)?;
    }
    start_session(w, OTHER, &elsewhere, "startup", false)
}

/// A `Bash` call of `id` in `session`'s run of `agent` with its result,
/// at `at`.
fn ran(
    w: &mut World,
    session: &str,
    agent: Option<&str>,
    id: &str,
    at: &str,
) -> Result<(), String> {
    let (call, result) = bash_lines(w, session, agent, id, "echo other", at)?;
    append(w, session, agent, &call)?;
    append(w, session, agent, &result)
}

/// A call run in the background in the run of `agent` of `session`, with
/// its completion event's line when `ended`.
fn in_background(
    w: &mut World,
    session: &str,
    agent: Option<&str>,
    id: &str,
    ended: bool,
) -> Result<(), String> {
    let (call, result, end) = background_lines(w, session, agent, id, EARLIER)?;
    append(w, session, agent, &call)?;
    append(w, session, agent, &result)?;
    if ended {
        append(w, session, agent, &end)?;
    }
    Ok(())
}

/// The `Agent` call `id` of the main run starting `agent`, one call of
/// the subagent's under `inner`, and the call's result.
fn subagent(w: &mut World, id: &str, agent: &str, inner: &str) -> Result<(), String> {
    let (call, result) = agent_lines(w, SESSION, None, id, agent, EARLIER)?;
    append(w, SESSION, None, &call)?;
    ran(w, SESSION, Some(agent), inner, EARLIER)?;
    append(w, SESSION, None, &result)
}

/// The `SendMessage` call and result Claude Code 2.1.337 recorded,
/// naming `agent` as resumed.
fn continued(w: &mut World, agent: &str) -> Result<(), String> {
    let lines = recorded_337("-w-subagent-continue", false)?;
    let result = lines
        .iter()
        .find(|l| l["toolUseResult"]["resumedAgentId"].is_string())
        .cloned()
        .ok_or("no recorded SendMessage result")?;
    let id = result["message"]["content"][0]["tool_use_id"].clone();
    let call = lines
        .iter()
        .find(|l| l["type"] == "assistant" && l["message"]["content"][0]["id"] == id)
        .cloned()
        .ok_or("no recorded SendMessage call")?;
    let mut result = result;
    result["toolUseResult"]["resumedAgentId"] = json!(agent);
    result["toolUseResult"]["revivedAgentId"] = json!(agent);
    let call = owned(w, call, SESSION, None, AT_CHECK);
    let result = owned(w, result, SESSION, None, AT_CHECK);
    append(w, SESSION, None, &call)?;
    append(w, SESSION, None, &result)
}

/// The `Agent` call `id` run in the background starting `agent`: its
/// call, and its result saying only that it was launched.
fn launched(w: &mut World, id: &str, agent: &str) -> Result<(), String> {
    let (mut call, mut result) = agent_lines(w, SESSION, None, id, agent, EARLIER)?;
    call["message"]["content"][0]["input"]["run_in_background"] = json!(true);
    result["toolUseResult"] = json!({"isAsync": true, "status": "async_launched",
        "agentId": agent});
    append(w, SESSION, None, &call)?;
    append(w, SESSION, None, &result)
}

/// The background-end line that ends the call `id`, in the main run.
fn ends(w: &mut World, id: &str) -> Result<(), String> {
    let (_, _, end) = background_lines(w, SESSION, None, id, EARLIER)?;
    append(w, SESSION, None, &end)
}

/// Copies of the calls and results of `agent`'s transcript as Claude
/// Code's "api-request-blob" lines, each with `extra` when given.
fn blobs(w: &mut World, agent: Option<&str>, extra: Option<&str>) -> Result<(), String> {
    let path = transcript_of(w, SESSION, agent);
    let held = fs::read_to_string(&path).map_err(err)?;
    let recorded = recorded_337("-w-subagent-default", false)?;
    let shape = recorded
        .iter()
        .find(|l| l["type"] == "api-request-blob")
        .ok_or("no recorded api-request-blob line")?;
    for line in held.lines() {
        let line: Value = serde_json::from_str(line).map_err(err)?;
        let Some(message) = line.get("message") else {
            continue;
        };
        let mut blob = shape.clone();
        blob["sessionId"] = json!(SESSION);
        blob["message"] = json!({"role": message["role"], "content": message["content"]});
        if let Some(agent) = agent {
            blob["agentId"] = json!(agent);
        }
        if let Some(key) = extra {
            blob[key] = json!("x");
        }
        append(w, SESSION, agent, &blob)?;
    }
    Ok(())
}

/// The end observation of the other session with no hook order: the
/// count it is taken from refuses the update while its hook runs.
fn end_unordered(w: &mut World) -> Result<(), String> {
    let store = home(w)?.store();
    let sql = |text: &str| {
        rusqlite::Connection::open(&store)
            .and_then(|c| c.execute_batch(text))
            .map_err(err)
    };
    sql("CREATE TRIGGER no_order BEFORE UPDATE ON hook_orders
         BEGIN SELECT RAISE(ABORT, 'no order'); END;")?;
    end_session(w, OTHER)?;
    sql("DROP TRIGGER no_order;")?;
    let held = crate::live::store(w)?.hook_observations().map_err(err)?;
    let end = held
        .iter()
        .find(|h| h.observation.hook == "SessionEnd")
        .ok_or("no end observation is held")?;
    match end.observation.hook_order {
        None => Ok(()),
        Some(order) => Err(format!("the end observation keeps hook order {order}")),
    }
}

/// The rows of another harness session's observations.
fn other_session_row(w: &mut World, row: &str) -> Result<bool, String> {
    match row {
        "a run of another harness session made a tool call, and each of its start observations keeps another worktree digest under the same device key" =>
        {
            other_elsewhere(w)?;
            ran(w, OTHER, None, THEIRS, AT_CHECK)?;
            plain_check(w)?;
        }
        "a run of another harness session made a tool call, and one of its start observations keeps the check's worktree digest" =>
        {
            other_elsewhere(w)?;
            other_here(w, "resume")?;
            ran(w, OTHER, None, THEIRS, EARLIER)?;
            plain_check(w)?;
        }
        "a run of another harness session made a tool call, and its start observations keep another worktree digest under a device key the node replaced since" =>
        {
            replaced_key(w)?;
        }
        "a run of another harness session in the worktree made a tool call, and its end observation comes before the check's first worktree match in hook order" =>
        {
            other_here(w, "startup")?;
            ran(w, OTHER, None, THEIRS, AT_CHECK)?;
            end_session(w, OTHER)?;
            plain_check(w)?;
        }
        "a run of another harness session in the worktree made a tool call, and its first start observation comes after the check's second worktree match in hook order" =>
        {
            plain_check(w)?;
            other_here(w, "startup")?;
            ran(w, OTHER, None, THEIRS, AT_CHECK)?;
        }
        "another harness session in the worktree ended before the check's first worktree match and was resumed between the two" =>
        {
            other_here(w, "startup")?;
            end_session(w, OTHER)?;
            check(w, None, |w| {
                other_here(w, "resume")?;
                ran(w, OTHER, None, THEIRS, EARLIER)
            })?;
        }
        "another harness session in the worktree has no end observation, as when its \"Stop\" hook reached its harness timeout and kept \"SessionEnd\" from starting (ASM-10)"
        | "another harness session's tool calls carry transcript timestamps before the check's call, and it has no end observation" =>
        {
            other_here(w, "startup")?;
            ran(w, OTHER, None, THEIRS, EARLIER)?;
            plain_check(w)?;
        }
        "another harness session in the worktree ended before the check, but left a call run in the background with no completion event" =>
        {
            other_here(w, "startup")?;
            in_background(w, OTHER, None, THEIRS, false)?;
            end_session(w, OTHER)?;
            plain_check(w)?;
        }
        "another harness session's end observation keeps no hook order" => {
            other_here(w, "startup")?;
            ran(w, OTHER, None, THEIRS, EARLIER)?;
            plain_check(w)?;
            end_unordered(w)?;
        }
        "another harness session in the worktree whose end observation comes before the check's first worktree match, which keeps no hook order" =>
        {
            other_here(w, "startup")?;
            ran(w, OTHER, None, THEIRS, EARLIER)?;
            end_unordered(w)?;
            plain_check(w)?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// The other session starts in another worktree under one device key,
/// which the node replaces before the check's matches.
fn replaced_key(w: &mut World) -> Result<(), String> {
    let identity = w.home.join("machine-id");
    set_env(
        w,
        "PARINN_TEST_NODE_IDENTITY",
        &identity.display().to_string(),
    );
    let become_node = |w: &mut World, name: &str| -> Result<(), String> {
        fs::write(&identity, name).map_err(err)?;
        let ran = core(w, &["ingest", "--all"], None, None)?;
        // It exits 1 for a transcript with no line yet, its node started
        // all the same.
        match ran.code {
            Some(0 | 1) => Ok(()),
            code => Err(format!("ingest exited {code:?}: {}", ran.stderr)),
        }
    };
    become_node(w, "one")?;
    other_elsewhere(w)?;
    ran(w, OTHER, None, THEIRS, AT_CHECK)?;
    become_node(w, "two")?;
    plain_check(w)?;
    let held = crate::live::store(w)?.hook_observations().map_err(err)?;
    let key = |find: &dyn Fn(&store::Observation) -> bool| {
        held.iter()
            .map(|h| &h.observation)
            .find(|o| find(o))
            .and_then(|o| o.worktree_digest.as_ref())
            .map(|d| d.key.clone())
            .ok_or("an observation keeps no worktree digest")
    };
    let theirs = key(&|o| o.harness_session == OTHER)?;
    let ours = key(&|o| o.worktree_match.is_some())?;
    if theirs == ours {
        return Err("the node did not replace its device key".to_owned());
    }
    Ok(())
}

/// The rows of runs with no start observation and of the check's own.
fn own_row(w: &mut World, row: &str) -> Result<bool, String> {
    match row {
        "a run that only \"parinn ingest\" recorded, with no start observation, made a tool call" =>
        {
            ran(w, OTHER, None, THEIRS, EARLIER)?;
            plain_check(w)?;
        }
        "a run of the check's harness session whose tool calls lie in two writers, one of its calls in a writer other than the one that holds the check's call" =>
        {
            plain_check(w)?;
            // The same run's transcript under a second project directory
            // goes to a second writer.
            let (call, result) = bash_lines(w, SESSION, None, THEIRS, "echo other", EARLIER)?;
            let second = w.home.join(".claude/projects/-w-two");
            fs::create_dir_all(&second).map_err(err)?;
            let text = format!("{call}\n{result}\n");
            fs::write(second.join(format!("{SESSION}.jsonl")), text).map_err(err)?;
        }
        "a call the check's run made in the background, whose only trace of its end was a \"queue-operation\" line later removed" =>
        {
            let (call, result, end) = background_lines(w, SESSION, None, THEIRS, EARLIER)?;
            append(w, SESSION, None, &call)?;
            append(w, SESSION, None, &result)?;
            for operation in ["enqueue", "remove"] {
                let queued = json!({"type": "queue-operation", "operation": operation,
                    "timestamp": EARLIER, "sessionId": SESSION,
                    "content": end["message"]["content"]});
                append(w, SESSION, None, &queued)?;
            }
            plain_check(w)?;
        }
        "the check's harness session's transcript holds bookkeeping lines copying its run's tool calls and tool results, as Claude Code's \"api-request-blob\" lines do" =>
        {
            subagent(w, "toolu_agent", AGENT, THEIRS)?;
            blobs(w, Some(AGENT), None)?;
            plain_check(w)?;
            blobs(w, None, None)?;
        }
        "the transcript holds an \"api-request-blob\" line copying a tool call, with a key beyond the shape recorded for its type, such as \"note\"" =>
        {
            subagent(w, "toolu_agent", AGENT, THEIRS)?;
            blobs(w, Some(AGENT), Some("note"))?;
            plain_check(w)?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// The rows of subagents' runs beside the check's.
fn subagent_row(w: &mut World, row: &str) -> Result<bool, String> {
    match row {
        "a foreground subagent of the check's run, whose parent link names an \"Agent\" call answered before the check's call" =>
        {
            subagent(w, "toolu_agent", AGENT, THEIRS)?;
            plain_check(w)?;
        }
        "a foreground subagent of the check's run, whose \"Agent\" call is made after the check's call is answered" =>
        {
            plain_check(w)?;
            subagent(w, "toolu_agent", AGENT, THEIRS)?;
        }
        "a foreground subagent of the check's run, whose \"Agent\" call is made in the same model reply as the check's call" =>
        {
            let (call, result) = agent_lines(w, SESSION, None, "toolu_agent", AGENT, EARLIER)?;
            append(w, SESSION, None, &call)?;
            check(w, None, |w| ran(w, SESSION, Some(AGENT), THEIRS, EARLIER))?;
            append(w, SESSION, None, &result)?;
        }
        "a foreground subagent of the check's run, whose \"Agent\" call was answered before the check's call, but which ran a call in the background" =>
        {
            let (call, result) = agent_lines(w, SESSION, None, "toolu_agent", AGENT, EARLIER)?;
            append(w, SESSION, None, &call)?;
            in_background(w, SESSION, Some(AGENT), THEIRS, true)?;
            append(w, SESSION, None, &result)?;
            plain_check(w)?;
        }
        "a subagent of the check's run whose agent id two \"Agent\" tool results name" => {
            subagent(w, "toolu_agent", AGENT, THEIRS)?;
            let (call, result) = agent_lines(w, SESSION, None, "toolu_again", AGENT, EARLIER)?;
            append(w, SESSION, None, &call)?;
            append(w, SESSION, None, &result)?;
            plain_check(w)?;
        }
        "a subagent of the check's harness session whose parent link names no tool call, as no \"Agent\" tool result names its agent id" =>
        {
            ran(w, SESSION, Some(AGENT), THEIRS, EARLIER)?;
            plain_check(w)?;
        }
        "a foreground subagent of the check's run, whose \"Agent\" call was answered before the check's call, continued later by a \"SendMessage\" tool result naming it by \"resumedAgentId\"" =>
        {
            subagent(w, "toolu_agent", AGENT, THEIRS)?;
            plain_check(w)?;
            continued(w, AGENT)?;
        }
        "the check runs in a subagent that a \"SendMessage\" tool result continued, as in Claude Code 2.1.337's \"subagent-continue\"" =>
        {
            let (call, result) = agent_lines(w, SESSION, None, THEIRS, AGENT, EARLIER)?;
            append(w, SESSION, None, &call)?;
            append(w, SESSION, None, &result)?;
            continued(w, AGENT)?;
            check(w, Some(AGENT), |_| Ok(()))?;
        }
        "a sibling subagent of the check's subagent, both started by one run, whose \"Agent\" call was answered before the call that started the check's subagent was made" =>
        {
            subagent(w, "toolu_sibling", SIBLING, THEIRS)?;
            let (call, result) = agent_lines(w, SESSION, None, "toolu_agent", AGENT, AT_CHECK)?;
            append(w, SESSION, None, &call)?;
            check(w, Some(AGENT), |_| Ok(()))?;
            append(w, SESSION, None, &result)?;
        }
        "a background subagent of the check's run, whose completion event comes before the check's call and which ran no call in the background" =>
        {
            launched(w, "toolu_agent", AGENT)?;
            ran(w, SESSION, Some(AGENT), THEIRS, AT_CHECK)?;
            ends(w, "toolu_agent")?;
            plain_check(w)?;
        }
        "a background subagent of the check's run whose interim background-end line comes before the check's call, while a call it ran in the background has no completion event" =>
        {
            launched(w, "toolu_agent", AGENT)?;
            in_background(w, SESSION, Some(AGENT), THEIRS, false)?;
            ends(w, "toolu_agent")?;
            plain_check(w)?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[given(
    regex = r"^((?:a run of |a run that only |another harness |a foreground |a subagent of |a sibling subagent |a background subagent |a call the check|the check runs |the check's harness |the transcript holds an ).+)$"
)]
fn beside_the_check(w: &mut World, row: String) -> Result<(), String> {
    w.section::<Ordering>().other = THEIRS;
    if other_session_row(w, &row)? || own_row(w, &row)? || subagent_row(w, &row)? {
        return Ok(());
    }
    Err(format!("no row reads {row:?}"))
}

#[when(regex = r#"^the agent runs "parinn result-receipt make" on that commit$"#)]
fn make_on_that_commit(w: &mut World) -> Result<(), String> {
    // The check has one match on each side, both "matches", for the
    // checked-out commit and its tree.
    let held = crate::live::store(w)?.hook_observations().map_err(err)?;
    let (commit, tree) = (state(w).commit.clone(), state(w).tree.clone());
    let found: Vec<_> = held
        .iter()
        .filter_map(|h| h.observation.worktree_match.as_ref())
        .filter(|m| m.tool_use_id == CHECK)
        .collect();
    let right = found.len() == 2
        && found.iter().all(|m| {
            m.state == store::WorktreeMatchState::Matches
                && m.commit_id.as_ref() == Some(&commit)
                && m.tree_id.as_ref() == Some(&tree)
        })
        && found[0].side != found[1].side;
    if !right {
        return Err(format!("the check's matches are {found:?}"));
    }
    make(w)
}

#[then(regex = r"^the check's result's tree is (.+)$")]
fn checks_tree(w: &mut World, tree: String) -> Result<(), String> {
    tree_is(w, &tree)
}

/// The writers whose log holds a tool call of `id`.
fn writers_of(w: &World, id: &str) -> Result<Vec<String>, String> {
    let store = crate::live::store(w)?;
    let mut found = Vec::new();
    for writer in store.writers().map_err(err)? {
        let calls = store.log(writer).map_err(err)?.into_iter().any(|e| {
            let line = e
                .content
                .as_ref()
                .and_then(|c| c["text"].as_str())
                .and_then(|t| serde_json::from_str::<Value>(t).ok());
            line.and_then(|l| l["message"]["content"].as_array().cloned())
                .is_some_and(|blocks| {
                    blocks
                        .iter()
                        .any(|b| b["type"] == "tool_use" && b["id"] == id)
                })
        });
        if calls {
            found.push(writer.to_string());
        }
    }
    Ok(found)
}

/// The audit entries counted under "result_receipt_unbound".
fn counted_unbound(w: &World) -> Result<usize, String> {
    Ok(Log::new(home(w)?.audit())
        .entries()
        .map_err(err)?
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("result_receipt_unbound"))
        .count())
}

/// The lines of `make`'s report that say a check is to be run again.
fn reported(w: &mut World) -> Result<Vec<String>, String> {
    let ran = state(w).make.as_ref().ok_or("make did not run")?;
    Ok(ran
        .stderr
        .lines()
        .filter(|l| l.contains("unbound"))
        .map(str::to_owned)
        .collect())
}

#[then(regex = r"^no check is reported to be run again$")]
fn none_reported(w: &mut World) -> Result<(), String> {
    let (lines, counted) = (reported(w)?, counted_unbound(w)?);
    if lines.is_empty() && counted == 0 {
        return Ok(());
    }
    Err(format!("reported {lines:?}, counted {counted}"))
}

#[then(
    regex = r#"^the result is reported with why, naming the other run by its writers, and counted under "result_receipt_unbound"$"#
)]
fn reported_and_counted(w: &mut World) -> Result<(), String> {
    let (lines, counted) = (reported(w)?, counted_unbound(w)?);
    let other = w.section::<Ordering>().other;
    let writers = writers_of(w, other)?;
    if writers.is_empty() {
        return Err(format!("no writer holds a call of {other}"));
    }
    let [line] = lines.as_slice() else {
        return Err(format!("reported {lines:?}"));
    };
    let why = [
        "a tool call of another run cannot be ordered against it (run ",
        "a tool call run in the background has no completion event (run ",
    ];
    let named = writers.iter().any(|writer| {
        why.iter()
            .any(|why| line.contains(&format!("unbound fmt: {why}{writer})")))
    });
    if named && counted == 1 {
        return Ok(());
    }
    Err(format!(
        "reported {line:?}, counted {counted}; the other run's writers are {writers:?}"
    ))
}

#[then(
    regex = r"^the decision read only the writer logs and the node's key set, no clock, no transcript timestamp and nothing on the disk$"
)]
fn decided_from_the_record(w: &mut World) -> Result<(), String> {
    let first = state(w).make.take().ok_or("make did not run")?;
    // With the worktrees and the transcripts gone, the same record gives
    // the same receipt and report.
    for dir in ["w", ".claude/projects"] {
        fs::remove_dir_all(w.home.join(dir)).map_err(err)?;
    }
    make(w)?;
    let again = state(w).make.as_ref().ok_or("make did not run")?;
    let results = |text: &str| -> Result<Value, String> {
        let receipt: Value = serde_json::from_str(text).map_err(err)?;
        Ok(receipt["body"]["results"].clone())
    };
    let unbound = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|l| l.contains("unbound"))
            .map(str::to_owned)
            .collect()
    };
    if results(&first.stdout)? != results(&again.stdout)?
        || unbound(&first.stderr) != unbound(&again.stderr)
    {
        return Err(format!(
            "with the disk gone make gave {} {:?}, before {} {:?}",
            again.stdout, again.stderr, first.stdout, first.stderr
        ));
    }
    Ok(())
}
