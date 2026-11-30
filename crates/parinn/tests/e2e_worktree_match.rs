//! REC-27's hook handlers end to end, the built core confined to its
//! boundary (ENG-12) in an isolated home: over a clone whose default
//! branch lists its checks, a planned check's `Bash` call records a
//! worktree match before and after it, in the worktree the session
//! binding names, and a call that is no planned check's records nothing.
//! On every path the handler writes nothing to the agent: no output,
//! nothing on stderr, exit 0 (§9.1). A git variable of the environment
//! the test runs in leaves a match `unknown`, never `matches`, audited.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]
#![allow(
    clippy::panic,
    reason = "a start the confinement refuses fails the test with its message"
)]
mod git_fixture;

use std::fs;
use std::path::Path;

use serde_json::json;
use testkit::TempDir;
use testkit::boundary::{Component, Confinement};

const LIST: &str = "fmt|cargo fmt\nlint|cargo clippy\n";

/// The variables that, set even empty, make git read configuration the
/// match cannot follow; the core inherits the test's environment, but
/// for `GIT_CONFIG_COUNT`, which [`quiet`] sets to give no setting.
const GIT_VARIABLES: [&str; 5] = [
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_CONFIG",
];

/// Runs the core with `args` in `home`, confined, on `input`, and
/// asserts it wrote nothing and exited 0. The development build's seam
/// widens the hook budget: under the confinement's trace on a loaded
/// runner, creating the store can outrun 150 ms, and the handler then
/// fails open and records nothing (NFR-02 has its own benchmark).
#[track_caller]
fn quiet(home: &Path, args: &[&str], input: &str) {
    let out = Confinement::of(Component::Core)
        .unwrap_or_else(|e| panic!("{e}"))
        .run_in(
            Path::new(env!("CARGO_BIN_EXE_parinn")),
            args,
            home,
            &[
                ("GIT_CONFIG_COUNT", "0"),
                ("PARINN_TEST_HOOK_BUDGET_MS", "20000"),
            ],
            Some(input.as_bytes()),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(out.status.code(), Some(0), "parinn {args:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "", "parinn {args:?}");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "", "parinn {args:?}");
}

/// The planned command of `check`, as `parinn result-receipt plan` gives it.
fn planned(home: &Path, repo: &Path, check: &str) -> String {
    let out = Confinement::of(Component::Core)
        .unwrap_or_else(|e| panic!("{e}"))
        .run_in(
            Path::new(env!("CARGO_BIN_EXE_parinn")),
            &[
                "result-receipt",
                "plan",
                "--checks",
                &repo.join(".parinn/checks").display().to_string(),
                "--script",
                "scripts/check.sh",
                "--program",
                "scripts/gate.sh",
            ],
            home,
            &[],
            None,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let plan: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let command = plan["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == check)
        .unwrap()["command"]
        .as_str()
        .unwrap()
        .to_owned();
    // Planned from the clone's top, the list named as the repository does.
    command.replace(
        &repo.join(".parinn/checks").display().to_string(),
        ".parinn/checks",
    )
}

fn tool_call(hook: &str, command: &str) -> String {
    json!({
        "session_id": "s1",
        "transcript_path": "/elsewhere/forged.jsonl",
        "cwd": "/elsewhere",
        "permission_mode": "default",
        "hook_event_name": hook,
        "tool_name": "Bash",
        "tool_input": {"command": command, "description": "Run a check"},
        "tool_use_id": "toolu_1",
    })
    .to_string()
}

/// A worktree match as the store at `store` holds it: its hook, tool
/// use id, side, commit id, tree id and state.
type Row = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
);

/// The worktree matches the store at `store` holds, in the order held.
fn matches(store: &Path) -> Vec<Row> {
    let conn = rusqlite::Connection::open(store).unwrap();
    let mut rows = conn
        .prepare(
            "SELECT hook, tool_use_id, side, commit_id, tree_id, state
             FROM worktree_matches
             JOIN hook_observations ON observation = id ORDER BY id",
        )
        .unwrap();
    rows.query_map([], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
        ))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

#[test]
fn a_planned_checks_call_records_its_worktree_matches_and_writes_nothing_to_the_agent() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    let repo = home.join("work").join("app");
    fs::create_dir_all(repo.join(".parinn")).unwrap();
    fs::write(repo.join(".parinn/checks"), LIST).unwrap();
    git_fixture::git(home, &repo, &["init", "-q"]);
    git_fixture::git(home, &repo, &["add", "."]);
    git_fixture::git(home, &repo, &["commit", "-q", "-m", "root"]);
    let commit = git_fixture::git(home, &repo, &["rev-parse", "HEAD"]);
    let tree = git_fixture::git(home, &repo, &["rev-parse", "HEAD^{tree}"]);
    let transcripts = home.join(".claude/projects/-work-app");
    fs::create_dir_all(&transcripts).unwrap();
    let transcript = transcripts.join("s1.jsonl");
    fs::write(&transcript, "").unwrap();
    let start = json!({
        "session_id": "s1",
        "transcript_path": transcript,
        "cwd": repo,
        "hook_event_name": "SessionStart",
        "source": "startup",
    });
    quiet(home, &["hook", "SessionStart"], &start.to_string());
    let store = home.join(".parinn/store.db");
    // The harness session's MCP server takes its session binding.
    rusqlite::Connection::open(&store)
        .unwrap()
        .execute("UPDATE hook_observations SET taken = 1", [])
        .unwrap();
    let fmt = planned(home, &repo, "fmt");

    quiet(
        home,
        &["hook", "PreToolUse"],
        &tool_call("PreToolUse", "echo hi"),
    );
    quiet(
        home,
        &["hook", "PreToolUse"],
        &tool_call("PreToolUse", &fmt),
    );
    quiet(
        home,
        &["hook", "PostToolUse"],
        &tool_call("PostToolUse", &fmt),
    );
    quiet(home, &["hook", "PostToolUse"], "not json");

    let found = matches(&store);
    assert_eq!(found.len(), 2, "{found:?}");
    let refused = GIT_VARIABLES
        .iter()
        .any(|name| std::env::var_os(name).is_some());
    let audit: String = fs::read_dir(home.join(".parinn/audit"))
        .unwrap()
        .map(|e| fs::read_to_string(e.unwrap().path()).unwrap_or_default())
        .collect();
    for ((hook, id, side, commit_id, tree_id, state), (want_hook, want_side)) in found
        .iter()
        .zip([("PreToolUse", "before"), ("PostToolUse", "after")])
    {
        assert_eq!(
            (hook.as_str(), id.as_str(), side.as_str()),
            (want_hook, "toolu_1", want_side)
        );
        assert_eq!(
            (commit_id.as_deref(), tree_id.as_deref()),
            (Some(commit.as_str()), Some(tree.as_str())),
            "the checked-out commit and its tree, as git names them"
        );
        // A clean worktree matches, unless a git variable of the test's
        // environment leaves it undecided, which is audited.
        assert_eq!(state, if refused { "unknown" } else { "matches" });
    }
    assert_eq!(audit.contains("worktree_match_unknown"), refused, "{audit}");
}
