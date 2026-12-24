//! The steps of REC-27: a planned check's `Bash` tool call records a
//! worktree match before and after it, and its result is bound to the
//! tree only when the record proves it clean. Every row runs the built
//! core's hook handlers over a clone the real `git` built in the
//! scenario's home, then `parinn result-receipt make`, and reads what the
//! record holds. Each core start runs under `strace`, so a row can fail on
//! a socket, a started program, a file opened outside the run's worktree
//! and git's own places, or a write into the repository.
//!
//! The fixture is `record_fixture`'s, shared with `record_ordering` (REC-29).

use std::fs;
use std::path::{Path, PathBuf};

use audit::log::Log;
use cucumber::{given, then, when};
use serde_json::{Value, json};

use crate::World;
use crate::lane::git;
use crate::record::home;
use crate::record_fixture::*;

// ---- REC-27's steps ----

#[given(
    regex = r#"^a run on a git worktree checked out at a commit, whose "\.gitignore" ignores "target/"$"#
)]
fn a_run_on_a_worktree(w: &mut World) -> Result<(), String> {
    setup(w)
}

#[given(
    regex = r#"^(the worktree matches the commit|a tracked file is edited|an untracked file no ignore rule matches is added|only an ignored file under "target/" is added|the commit's "\.gitignore" also holds a "!" rule|the index is written in a version ParleyInn does not support|the worktree is too large to read before the hook budget's deadline|the commit holds a symbolic link that resolves outside the worktree|the run's harness session has no binding an MCP server took|the default branch holds no list of checks at the planned path|the default branch's list of checks does not parse|the default branch's list of checks is an object larger than 16 MiB|the worktree's copy of the list of checks names a command the default branch's does not|the OS user's "~/\.gitconfig" includes another configuration file|the OS user's "~/\.gitconfig" names its own "core\.excludesFile"|the "ignore" file of git's XDG configuration directory ignores "notes/", and only a file under "notes/" is added)$"#
)]
fn the_worktree_is(w: &mut World, row: String) -> Result<(), String> {
    match row.as_str() {
        "the worktree matches the commit" => {}
        r if r.starts_with("the OS user's") || r.starts_with("the \"ignore\" file") => {
            git_configuration(w, r)?;
        }
        r if r.contains("list of checks") => list_of_checks(w, r)?,
        r => worktree_content(w, r)?,
    }
    // The list's own rows move the commit checked out.
    head(w)
}

fn write_in(dir: &Path, path: &str, text: &str) -> Result<(), String> {
    let path = dir.join(path);
    fs::create_dir_all(path.parent().ok_or("no parent")?).map_err(err)?;
    fs::write(path, text).map_err(err)
}

fn commit_all(w: &World, repo: &Path) -> Result<(), String> {
    git(w, repo, &["add", "-A"])?;
    git(w, repo, &["commit", "-q", "-m", "row"])?;
    Ok(())
}

/// The reason a row expects each `unknown` to be audited with, when the
/// commit and tree were read before it.
fn unfollowed(w: &mut World) {
    let steps = state(w);
    steps.why = Some("worktree match unknown: a layout or setting it does not follow");
    steps.ids_required = true;
}

/// The rows that change the worktree, its commit or its index.
fn worktree_content(w: &mut World, row: &str) -> Result<(), String> {
    let repo = state(w).repo.clone();
    match row {
        "a tracked file is edited" => write_in(&repo, "src/lib.rs", "pub fn g() {}\n"),
        "an untracked file no ignore rule matches is added" => {
            write_in(&repo, "src/new.rs", "new\n")
        }
        "only an ignored file under \"target/\" is added" => {
            write_in(&repo, "target/out", "built\n")
        }
        "the commit's \".gitignore\" also holds a \"!\" rule" => {
            write_in(&repo, ".gitignore", "target/\n!keep\n")?;
            unfollowed(w);
            commit_all(w, &repo)
        }
        "the index is written in a version ParleyInn does not support" => {
            unfollowed(w);
            version_4(w, &repo)
        }
        "the worktree is too large to read before the hook budget's deadline" => {
            too_large(w, &repo)?;
            let steps = state(w);
            // The read stops 1 s in, and the rest of the budget is the
            // store's, however slow a loaded machine writes (NFR-02).
            steps.budget_ms = Some(6_000);
            steps.write_margin_ms = Some(5_000);
            // A match stats each file, and 2 ms a stat is 4 s for them
            // all, so no machine is fast enough to read the worktree in
            // that 1 s.
            steps.stat_delay_us = Some(2_000);
            steps.why = Some("worktree match unknown: the hook budget passed");
            steps.ids_required = true;
            Ok(())
        }
        "the commit holds a symbolic link that resolves outside the worktree" => {
            write_in(&w.home, "outside/secret", "not what the link's text says\n")?;
            std::os::unix::fs::symlink(w.home.join("outside/secret"), repo.join("link"))
                .map_err(err)?;
            commit_all(w, &repo)
        }
        "the run's harness session has no binding an MCP server took" => {
            let steps = state(w);
            steps.unbound_session = true;
            steps.why = Some(
                "worktree match unknown: no SessionStart hook observation an MCP server took names the worktree",
            );
            Ok(())
        }
        other => Err(format!("no worktree row reads {other:?}")),
    }
}

fn version_4(w: &World, repo: &Path) -> Result<(), String> {
    let args = [
        "update-index",
        "--force-write-index",
        "--index-version",
        "4",
    ];
    git(w, repo, &args)?;
    let index = fs::read(repo.join(".git/index")).map_err(err)?;
    if index.get(4..8) == Some(&[0, 0, 0, 4]) {
        return Ok(());
    }
    Err("the index is not written in version 4".to_owned())
}

/// Commits `list` as the list on the default branch, none removing it,
/// and moves the row's branch to it.
fn commit_list(w: &World, repo: &Path, list: Option<&str>) -> Result<(), String> {
    git(w, repo, &["checkout", "-q", "main"])?;
    match list {
        Some(list) => fs::write(repo.join(LIST_PATH), list).map_err(err)?,
        None => fs::remove_file(repo.join(LIST_PATH)).map_err(err)?,
    }
    commit_all(w, repo)?;
    git(w, repo, &["checkout", "-q", "-B", BRANCH])?;
    Ok(())
}

/// The rows about the list of checks.
fn list_of_checks(w: &mut World, row: &str) -> Result<(), String> {
    let repo = state(w).repo.clone();
    let why = match row {
        "the default branch holds no list of checks at the planned path" => {
            commit_list(w, &repo, None)?;
            "worktree match unknown: the default branch holds no list of checks at its path"
        }
        "the default branch's list of checks does not parse" => {
            commit_list(w, &repo, Some("no separator here\n"))?;
            "worktree match unknown: the default branch's list of checks does not parse"
        }
        "the default branch's list of checks is an object larger than 16 MiB" => {
            let big = format!("{LIST}{}", "# padding\n".repeat(1_700_000));
            commit_list(w, &repo, Some(&big))?;
            "worktree match unknown: the default branch's list of checks could not be read"
        }
        "the worktree's copy of the list of checks names a command the default branch's does not" =>
        {
            return write_in(&repo, LIST_PATH, "fmt|cargo fmt\nextra|cargo test\n");
        }
        other => return Err(format!("no list row reads {other:?}")),
    };
    state(w).why = Some(why);
    Ok(())
}

/// The rows about the OS user's git configuration.
fn git_configuration(w: &mut World, row: &str) -> Result<(), String> {
    match row {
        "the OS user's \"~/.gitconfig\" includes another configuration file" => {
            write_in(
                &w.home,
                ".gitconfig",
                "[include]\n\tpath = ~/.gitconfig-more\n",
            )?;
            unfollowed(w);
        }
        "the OS user's \"~/.gitconfig\" names its own \"core.excludesFile\"" => {
            write_in(
                &w.home,
                ".gitconfig",
                "[core]\n\texcludesFile = ~/ignored\n",
            )?;
            unfollowed(w);
        }
        _ => {
            write_in(&w.home, ".config/git/ignore", "notes/\n")?;
            let repo = state(w).repo.clone();
            write_in(&repo, "notes/todo", "later\n")?;
        }
    }
    Ok(())
}

/// Commits 2,000 small files, so a match walks them all: at the row's
/// stat delay, far more work than its hook budget leaves time for, and
/// well within every other bound a match has.
fn too_large(w: &mut World, repo: &Path) -> Result<(), String> {
    for dir in 0..20 {
        let path = repo.join(format!("many/{dir}"));
        fs::create_dir_all(&path).map_err(err)?;
        for file in 0..100 {
            fs::write(path.join(file.to_string()), "x\n").map_err(err)?;
        }
    }
    git(w, repo, &["add", "-A"])?;
    git(w, repo, &["commit", "-q", "-m", "many"])?;
    Ok(())
}

/// What a row's call does.
#[derive(Debug, Default, Clone, Copy)]
struct Call {
    edits: bool,
    background: bool,
    pre: u8,
    post: u8,
    subagent: Option<bool>,
}

const PLAIN: &str = "the \"Bash\" tool call of a planned check in the foreground";

/// What follows [`PLAIN`] in each row's call, with what it does and what
/// stands beside it.
const AFTER_PLAIN: [(&str, Call, Between); 18] = [
    ("", PLAIN_CALL, Between::Nothing),
    (
        ", editing a tracked file",
        Call {
            edits: true,
            ..PLAIN_CALL
        },
        Between::Nothing,
    ),
    (
        ", its hook \"PreToolUse\" run twice",
        Call {
            pre: 2,
            ..PLAIN_CALL
        },
        Between::Nothing,
    ),
    (
        ", its hook \"PostToolUse\" run twice",
        Call {
            post: 2,
            ..PLAIN_CALL
        },
        Between::Nothing,
    ),
    (
        ", its hook \"PreToolUse\" not run",
        Call {
            pre: 0,
            ..PLAIN_CALL
        },
        Between::Nothing,
    ),
    (
        ", its hook \"PostToolUse\" not run",
        Call {
            post: 0,
            ..PLAIN_CALL
        },
        Between::Nothing,
    ),
    (
        ", beside another tool call of the run recorded between its two worktree matches",
        PLAIN_CALL,
        Between::SameRun,
    ),
    (
        ", beside a tool call of a sibling subagent's run in that worktree recorded between its two worktree matches",
        Call {
            subagent: Some(true),
            ..PLAIN_CALL
        },
        Between::Sibling,
    ),
    (
        ", beside a tool call of another run on this node whose transcript timestamps show it answered before the check's call",
        PLAIN_CALL,
        Between::OtherRunEarlier,
    ),
    (
        ", beside a tool call of another run on this node that no tool result answers",
        PLAIN_CALL,
        Between::OtherRunUnanswered,
    ),
    (
        ", while a subagent run the run started in the foreground has not ended",
        PLAIN_CALL,
        Between::SubagentRunning,
    ),
    (
        ", after a command the run started in the background whose end the harness has not yet announced in its transcript",
        PLAIN_CALL,
        Between::Unannounced,
    ),
    (
        ", beside a tool call of another harness session in that worktree with no end observation",
        PLAIN_CALL,
        Between::OtherSession,
    ),
    (
        ", while a command the run started in the background still runs",
        PLAIN_CALL,
        Between::StillRuns,
    ),
    (
        ", after a subagent run the run started in the foreground ended, its parent link naming the run's \"Agent\" tool call answered before the check's call",
        PLAIN_CALL,
        Between::SubagentEnded,
    ),
    (
        ", after a command the run started in the background whose completion event its background-end line recorded before the check's call",
        PLAIN_CALL,
        Between::Completed,
    ),
    (
        ", beside a tool call of another harness session whose start observation keeps another worktree digest",
        PLAIN_CALL,
        Between::Elsewhere,
    ),
    (
        ", beside a tool call of another harness session whose end observation comes before the check's first worktree match in hook order",
        PLAIN_CALL,
        Between::EndedBefore,
    ),
];

const PLAIN_CALL: Call = Call {
    edits: false,
    background: false,
    pre: 1,
    post: 1,
    subagent: None,
};

/// The command `planned` with its entry digest changed.
fn other_digest(command: &str) -> Result<String, String> {
    let digest = command
        .split(' ')
        .skip_while(|w| *w != "--entry-digest")
        .nth(1)
        .ok_or("no entry digest")?;
    let other: String = digest
        .chars()
        .map(|c| if c == '0' { '1' } else { '0' })
        .collect();
    Ok(command.replace(digest, &other))
}

/// The command each row's call runs, what it does and what stands beside
/// it.
fn row_of(w: &mut World, call: &str) -> Result<(String, Call, Between), String> {
    let planned_command = state(w).planned.clone();
    if let Some(rest) = call.strip_prefix(PLAIN)
        && let Some((_, row, beside)) = AFTER_PLAIN.iter().find(|r| r.0 == rest)
    {
        return Ok((planned_command, *row, *beside));
    }
    let background = Call {
        background: true,
        ..PLAIN_CALL
    };
    let (command, row) = match call {
        "the \"Bash\" tool call of a planned check in the background" => {
            (planned_command, background)
        }
        "the \"Bash\" tool call of a planned check in a subagent's run whose hook inputs carry no \"agent_id\", so its worktree matches name the main run" => {
            (
                planned_command,
                Call {
                    subagent: Some(false),
                    ..PLAIN_CALL
                },
            )
        }
        "the \"Bash\" tool call of a planned check in a subagent's run, its worktree matches naming that run by the hook input's \"agent_id\"" => {
            (
                planned_command,
                Call {
                    subagent: Some(true),
                    ..PLAIN_CALL
                },
            )
        }
        other => (no_check_command(w, other, &planned_command)?, PLAIN_CALL),
    };
    Ok((command, row, Between::Nothing))
}

/// The command of a row's call that is no planned check's.
fn no_check_command(w: &mut World, call: &str, planned_command: &str) -> Result<String, String> {
    state(w).no_check = true;
    match call {
        "a \"Bash\" tool call that runs no planned check" => Ok("echo hi".to_owned()),
        "a \"Bash\" tool call whose command differs from the planned one only in its entry digest" => {
            other_digest(planned_command)
        }
        "a \"Bash\" tool call of that command" => {
            let list = fs::read_to_string(state(w).repo.join(LIST_PATH)).map_err(err)?;
            let command = planned(w, &list, "extra")?;
            planned(w, LIST, "fmt")?;
            Ok(command)
        }
        other => Err(format!("no call reads {other:?}")),
    }
}

#[when(regex = r#"^the run makes (the "Bash" tool call .*|a "Bash" tool call.*)$"#)]
fn the_run_makes(w: &mut World, call: String) -> Result<(), String> {
    let repo = state(w).repo.clone();
    let bound = !state(w).unbound_session;
    start_session(w, SESSION, &repo, "startup", bound)?;
    state(w).before = listing(&repo)?;
    let (command, row, beside) = row_of(w, &call)?;
    between(w, row, &command, beside)
}

/// What stands beside the check's call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Between {
    Nothing,
    SameRun,
    Sibling,
    OtherRunEarlier,
    OtherRunUnanswered,
    SubagentRunning,
    Unannounced,
    OtherSession,
    StillRuns,
    SubagentEnded,
    Completed,
    Elsewhere,
    EndedBefore,
}

/// A call of `echo` by another harness session's transcript, at `at`, with
/// its result when `answered`.
pub(crate) fn other_call(w: &mut World, id: &str, at: &str, answered: bool) -> Result<(), String> {
    let (call, result) = bash_lines(w, OTHER, None, id, "echo other", at)?;
    append(w, OTHER, None, &call)?;
    if answered {
        append(w, OTHER, None, &result)?;
    }
    Ok(())
}

/// The sibling subagent's agent id.
const SIBLING: &str = "b2222222222222222";

/// A `Bash` call of `echo` and its result, in `agent`'s run, under `id`.
fn echo(w: &mut World, agent: Option<&str>, id: &str) -> Result<(), String> {
    let (call, result) = bash_lines(w, SESSION, agent, id, "echo one", AT_CHECK)?;
    append(w, SESSION, agent, &call)?;
    append(w, SESSION, agent, &result)
}

/// What happens before the check's call: other sessions and runs, and
/// the run's earlier background and subagent work.
fn before_check(w: &mut World, beside: Between) -> Result<(), String> {
    let repo = state(w).repo.clone();
    match beside {
        Between::OtherSession => {
            start_session(w, OTHER, &repo, "startup", false)?;
            other_call(w, "toolu_other", EARLIER, true)
        }
        Between::Elsewhere => {
            let elsewhere = w.home.join("w/elsewhere");
            clone(w, &elsewhere)?;
            start_session(w, OTHER, &elsewhere, "startup", false)?;
            other_call(w, "toolu_other", AT_CHECK, true)
        }
        Between::EndedBefore => {
            start_session(w, OTHER, &repo, "startup", false)?;
            other_call(w, "toolu_other", AT_CHECK, true)?;
            end_session(w, OTHER)
        }
        Between::OtherRunEarlier => other_call(w, "toolu_other", EARLIER, true),
        Between::OtherRunUnanswered => other_call(w, "toolu_other", EARLIER, false),
        Between::Unannounced | Between::StillRuns | Between::Completed => {
            in_background_before(w, beside)
        }
        Between::SubagentEnded => {
            let (call, result) = agent_lines(w, SESSION, None, "toolu_agent", AGENT, EARLIER)?;
            append(w, SESSION, None, &call)?;
            echo(w, Some(AGENT), "toolu_inner")?;
            append(w, SESSION, None, &result)
        }
        Between::Nothing | Between::SameRun | Between::Sibling | Between::SubagentRunning => Ok(()),
    }
}

/// A command the run started in the background before the check: its end
/// recorded, only queued, or neither.
fn in_background_before(w: &mut World, beside: Between) -> Result<(), String> {
    let (call, result, end) = background_lines(w, SESSION, None, "toolu_bg", EARLIER)?;
    append(w, SESSION, None, &call)?;
    append(w, SESSION, None, &result)?;
    match beside {
        Between::Completed => append(w, SESSION, None, &end),
        Between::Unannounced => {
            // Only its queue operation: no background-end line.
            let queued = json!({"type": "queue-operation", "operation": "enqueue",
                "timestamp": EARLIER, "sessionId": SESSION,
                "content": end["message"]["content"]});
            append(w, SESSION, None, &queued)
        }
        _ => Ok(()),
    }
}

/// Makes the `Agent` calls that start the check's own subagent, when it
/// has one, and another's beside it, in the same reply; the results to
/// append once they end.
fn start_agents(w: &mut World, sub: Option<&str>, beside: Between) -> Result<Vec<Value>, String> {
    let mut ending = Vec::new();
    if let Some(agent) = sub {
        let (call, result) = agent_lines(w, SESSION, None, "toolu_agent", agent, AT_CHECK)?;
        append(w, SESSION, None, &call)?;
        ending.push(result);
    }
    if matches!(beside, Between::Sibling | Between::SubagentRunning) {
        let (call, result) = agent_lines(w, SESSION, None, "toolu_sibling", SIBLING, AT_CHECK)?;
        append(w, SESSION, None, &call)?;
        if beside == Between::Sibling {
            ending.push(result);
        } else {
            echo(w, Some(SIBLING), "toolu_inner")?;
        }
    }
    Ok(ending)
}

/// Runs the hooks and writes the transcript lines of the row's call with
/// what stands beside it, in the order a harness would, then `make`.
fn between(w: &mut World, row: Call, command: &str, beside: Between) -> Result<(), String> {
    // Whether the check is the call of a subagent's run, and with the
    // agent id in its hook inputs.
    let sub = row.subagent.map(|_| AGENT);
    let in_hooks = row.subagent.filter(|with| *with).map(|_| AGENT);
    before_check(w, beside)?;
    let ending = start_agents(w, sub, beside)?;
    let (call, result) = bash_lines(w, SESSION, sub, CHECK, command, AT_CHECK)?;
    append(w, SESSION, sub, &call)?;
    let input = |event| call_input(event, SESSION, CHECK, command, in_hooks, row.background);
    for _ in 0..row.pre {
        hook(w, "PreToolUse", &input("PreToolUse"))?;
    }
    match beside {
        Between::SameRun => echo(w, sub, "toolu_beside")?,
        Between::Sibling => echo(w, Some(SIBLING), "toolu_inner")?,
        _ => {}
    }
    if row.edits {
        let file = state(w).repo.join("src/lib.rs");
        fs::write(file, "pub fn edited() {}\n").map_err(err)?;
        state(w).edited = true;
    }
    for _ in 0..row.post {
        hook(w, "PostToolUse", &input("PostToolUse"))?;
    }
    append(w, SESSION, sub, &result)?;
    for line in ending {
        append(w, SESSION, None, &line)?;
    }
    if row.background {
        state(w).why = Some("worktree match unknown: the call runs in the background");
        state(w).ids_required = false;
    }
    make(w)
}

/// What a `Then` cell says of one side's matches: how many, of which
/// state, and whether they name the main run.
fn side(cell: &str) -> Result<(usize, &str, bool), String> {
    if cell == "no worktree match" {
        return Ok((0, "", false));
    }
    let main = cell.ends_with(" naming the main run");
    let count = if cell.starts_with("one ") {
        1
    } else if cell.starts_with("two ") {
        2
    } else {
        return Err(format!("unknown cell {cell:?}"));
    };
    let state = cell.split('"').nth(1).ok_or("no state")?;
    Ok((count, state, main))
}

#[then(
    regex = r#"^the record holds, for the call's tool-use id, (.+) before the call and (.+) after it, each worktree match a structural hook observation carrying the checked-out commit id, its tree id and whether the worktree matches that commit$"#
)]
fn record_holds(w: &mut World, before: String, after: String) -> Result<(), String> {
    let main_run = observations(w)?
        .into_iter()
        .find(|(_, c)| c["hook"] == "SessionStart" && c["harness_session"] == SESSION)
        .map(|(_, c)| c["run"].clone())
        .ok_or("the record holds no start observation")?;
    let (commit, tree, ids) = {
        let steps = state(w);
        (steps.commit.clone(), steps.tree.clone(), steps.ids_required)
    };
    for (cell, at) in [(before, "before"), (after, "after")] {
        let (count, want, names_main) = side(&cell)?;
        let found = matches(w, CHECK, at)?;
        if found.len() != count {
            return Err(format!(
                "{at}: {} matches, want {count}: {found:?}",
                found.len()
            ));
        }
        for m in found {
            if m["state"] != want {
                return Err(format!("{at}: state is {m}, want {want}"));
            }
            // A match that could not be decided may have read neither id;
            // one that was decided names exactly what is checked out, and
            // neither names another.
            let named = (m.get("commit_id"), m.get("tree_id"));
            let right = named == (Some(&json!(commit)), Some(&json!(tree)));
            let absent = named == (None, None);
            if !(right || absent && want == "unknown" && !ids) {
                return Err(format!(
                    "{at}: match names {named:?}, want {commit} {tree}: {m}"
                ));
            }
            if names_main && (m["run"] != main_run || m.get("agent_id").is_some()) {
                return Err(format!("{at}: match does not name the main run: {m}"));
            }
        }
    }
    Ok(())
}

/// The fields a worktree match may hold: its tool-use id, commit and tree,
/// state, agent id, worktree digest with its key, hook order, harness
/// session and run; and, as every hook observation's, the hook, the side
/// it was taken on and where REC-19 places it.
const FIELDS: [&str; 13] = [
    "tool_use_id",
    "commit_id",
    "tree_id",
    "state",
    "agent_id",
    "worktree_digest",
    "digest_key",
    "hook_order",
    "harness_session",
    "run",
    "hook",
    "side",
    "offset",
];

#[then(
    regex = r#"^no worktree match carries the command, a path, a branch name or the tool response, beside those fields only the hook input's "agent_id", the worktree digest, its hook order and the harness session and run it belongs to$"#
)]
fn matches_carry_nothing_else(w: &mut World) -> Result<(), String> {
    let (planned, home) = (state(w).planned.clone(), real_home(w)?);
    let held: Vec<Value> = observations(w)?
        .into_iter()
        .map(|(_, c)| c)
        .filter(|c| c.get("side").is_some())
        .collect();
    let forbidden = [
        planned.as_str(),
        LIST_PATH,
        "/elsewhere",
        BRANCH,
        "main",
        RESPONSE,
        "echo",
    ];
    for m in &held {
        let text = m.to_string();
        if let Some(found) = forbidden.iter().find(|f| text.contains(*f)) {
            return Err(format!("a worktree match holds {found:?}: {text}"));
        }
        if text.contains(&home.display().to_string()) {
            return Err(format!("a worktree match holds a path: {text}"));
        }
        let keys = m.as_object().ok_or("a match is no object")?.keys();
        if let Some(key) = keys.into_iter().find(|k| !FIELDS.contains(&k.as_str())) {
            return Err(format!("a worktree match keeps {key:?}: {text}"));
        }
    }
    Ok(())
}

#[then(
    regex = r#"^each hook handler wrote nothing on stdout or stderr and exited 0, so no hook context attachment reaches the model$"#
)]
fn hooks_wrote_nothing(w: &mut World) -> Result<(), String> {
    let steps = state(w);
    if steps.hooks.is_empty() {
        return Err("no hook handler ran".to_owned());
    }
    match steps
        .hooks
        .iter()
        .find(|r| (r.code, r.stdout.as_str(), r.stderr.as_str()) != (Some(0), "", ""))
    {
        Some(r) => Err(format!(
            "{:?}: {:?} {:?} {:?}",
            r.args, r.code, r.stdout, r.stderr
        )),
        None => Ok(()),
    }
}

#[then(regex = r"^the call's result's tree is (.+)$")]
fn result_tree(w: &mut World, tree: String) -> Result<(), String> {
    tree_is(w, &tree)
}

#[then(regex = r#"^each "unknown" is counted and audited with why$"#)]
fn unknowns_audited(w: &mut World) -> Result<(), String> {
    let unknown = observations(w)?
        .iter()
        .filter(|(_, c)| c["state"] == "unknown")
        .count();
    let audited: Vec<String> = Log::new(home(w)?.audit())
        .entries()
        .map_err(err)?
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("worktree_match_unknown"))
        .map(|e| e.detail)
        .collect();
    if audited.len() != unknown {
        return Err(format!("{unknown} unknown matches, audited {audited:?}"));
    }
    match state(w).why {
        Some(why) if audited.iter().any(|d| d != why) => {
            Err(format!("audited {audited:?}, want {why:?}"))
        }
        None if unknown > 0 => Err("the row names no reason for its unknowns".to_owned()),
        _ => Ok(()),
    }
}

/// The paths the successful opens of `trace` resolved to, and whether each
/// open asked to write.
fn opened(trace: &str) -> Vec<(PathBuf, bool)> {
    trace
        .lines()
        .filter(|l| l.contains("open"))
        .filter_map(|l| {
            let (call, result) = l.rsplit_once(" = ")?;
            let path = result.split_once('<')?.1.rsplit_once('>')?.0;
            let writes = ["O_WRONLY", "O_RDWR", "O_CREAT"]
                .iter()
                .any(|f| call.contains(f));
            Some((PathBuf::from(path), writes))
        })
        .collect()
}

/// Fails when `ran` opened a socket, started a program or a process, or
/// opened under the home a file outside what a hook handler may read.
fn confined(ran: &Ran, home: &Path, repo: &Path, no_check: bool) -> Result<(), String> {
    let lines = || ran.trace.lines();
    let network = ["socket(", "socketpair(", "connect(", "io_uring_setup("];
    if let Some(l) = lines().find(|l| network.iter().any(|n| l.contains(n))) {
        return Err(format!("a network call: {l}"));
    }
    let programs = lines().filter(|l| l.contains("execve(")).count();
    if programs != 1 {
        return Err(format!("{programs} programs ran, want the core alone"));
    }
    let forked = lines().find(|l| {
        (l.contains(" clone(") || l.contains(" clone3(") || l.contains("fork("))
            && !l.contains("CLONE_THREAD")
    });
    if let Some(l) = forked {
        return Err(format!("a process was started: {l}"));
    }
    let allowed = [
        repo.to_path_buf(),
        home.join(".parinn"),
        home.join(".claude"),
        home.join(".gitconfig"),
        home.join(".config/git"),
        home.join("managed_policy.toml"),
        home.join("strace.out"),
    ];
    for (path, writes) in opened(&ran.trace) {
        if !path.starts_with(home) {
            continue;
        }
        // Its ancestors are opened on the way to the worktree.
        let ancestor = repo.starts_with(&path);
        if !ancestor && !allowed.iter().any(|a| path.starts_with(a)) {
            return Err(format!("opened {} outside its places", path.display()));
        }
        if writes && (path.starts_with(repo) || path.starts_with(home.join(".config"))) {
            return Err(format!("opened {} to write", path.display()));
        }
        // A call that is no planned check's reads the list from the git
        // objects alone, never a file of the worktree.
        let of_worktree = path.starts_with(repo) && !path.starts_with(repo.join(".git"));
        if no_check && of_worktree && path.is_file() {
            return Err(format!("read the worktree's {}", path.display()));
        }
    }
    let changed = [
        "unlink", "rename", "mkdir", "rmdir", "truncate", "chmod", "utime",
    ];
    let shown = repo.display().to_string();
    if let Some(l) = lines().find(|l| l.contains(&shown) && changed.iter().any(|c| l.contains(c))) {
        return Err(format!("changed the repository: {l}"));
    }
    Ok(())
}

#[then(
    regex = r#"^ParleyInn read the worktree and git data inside the core, with no socket opened, no program started and each symbolic link hashed as its target text, never followed, only inside the run's worktree and its repository's git directory, and git's own fixed configuration files read-only at their fixed places, within the hook budget, reading no worktree for a call that is no planned check, and wrote nothing in the repository$"#
)]
fn read_inside_the_core(w: &mut World) -> Result<(), String> {
    let home_path = real_home(w)?;
    let repo = fs::canonicalize(&state(w).repo).map_err(err)?;
    let steps = state(w);
    let no_check = steps.no_check;
    for ran in &steps.hooks {
        // Only the tool call's hooks read a worktree for a call.
        let tool = ran.args.iter().any(|a| a.contains("ToolUse"));
        confined(ran, &home_path, &repo, no_check && tool)?;
    }
    // The trace names the paths a planned check's call opened, so the
    // checks above judged real opens.
    let read_git = steps.hooks.iter().any(|r| {
        r.args
            .iter()
            .any(|a| a == "PreToolUse" || a == "PostToolUse")
            && opened(&r.trace).iter().any(|(p, _)| p.starts_with(&repo))
    });
    let planned_call = !no_check;
    if planned_call && !steps.unbound_session && !read_git {
        return Err("no trace shows the worktree being read".to_owned());
    }
    let over = Log::new(home(w)?.audit())
        .entries()
        .map_err(err)?
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("hook_budget_exceeded"))
        .count();
    if over != 0 {
        return Err(format!("{over} hook handlers ran past their budget"));
    }
    let steps = state(w);
    let mut now = listing(&repo)?;
    let mut before = steps.before.clone();
    if steps.edited {
        let edited = repo.join("src/lib.rs");
        now.retain(|f| f.0 != edited);
        before.retain(|f| f.0 != edited);
    }
    if now != before {
        return Err("a file of the repository changed, or appeared".to_owned());
    }
    Ok(())
}

/// The hook attachments of the `PreToolUse` and `PostToolUse` hooks in the
/// recorded transcript of `dir`.
fn tool_hook_lines(dir: &str) -> Result<usize, String> {
    Ok(recorded_337(dir, false)?
        .iter()
        .filter(|l| {
            l["type"] == "attachment"
                && l["attachment"]["hookEvent"]
                    .as_str()
                    .is_some_and(|e| e.ends_with("ToolUse") || e == "PostToolUseFailure")
        })
        .count())
}

#[then(
    regex = r#"^the hooks that record worktree matches stay uninstalled until recordings on a supported Claude Code release show that their empty answer with exit 0 puts nothing where the model reads it$"#
)]
fn installed_only_once_recorded(w: &mut World) -> Result<(), String> {
    let ran = core(w, &["install", "--yes"], None, None)?;
    if ran.code != Some(0) {
        return Err(format!("install exited {:?}: {}", ran.code, ran.stderr));
    }
    let installs = ran.stdout.contains("parinn hook PreToolUse")
        || ran.stdout.contains("parinn hook PostToolUse");
    // 2.1.337's recordings: the hooks answering nothing leave no line;
    // the same hooks printing text leave one, so the reading can see one.
    let shown = tool_hook_lines("-w-tools-empty")? == 0 && tool_hook_lines("-w-tools-plain")? > 0;
    if installs && !shown {
        return Err("install registers the tool hooks with no recording behind it".to_owned());
    }
    Ok(())
}
