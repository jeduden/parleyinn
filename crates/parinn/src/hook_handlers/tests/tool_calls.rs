//! The tool call hooks' handlers through `parinn hook` (REC-27, §9.1):
//! a planned check's `Bash` call records its worktree matches, any other
//! call records nothing, and no path writes to the agent.

use super::super::tool_call;
use super::*;

/// A `Bash` tool call's hook input of `hook` in Claude Code 2.1.296's
/// recorded shape, in harness session `s1`, running `command`. Its
/// `cwd` names a directory the handler must not read.
fn tool_call(hook: &str, command: &str, background: bool) -> String {
    let mut input = json!({
        "session_id": "s1",
        "transcript_path": "/elsewhere/forged.jsonl",
        "cwd": "/elsewhere",
        "prompt_id": "42e901b2-9dbf-4f74-aa71-f03b443f2fee",
        "permission_mode": "default",
        "effort": {"level": "medium"},
        "hook_event_name": hook,
        "tool_name": "Bash",
        "tool_input": {"command": command, "description": "Run a check"},
        "tool_use_id": "toolu_1",
    });
    if background {
        input["tool_input"]["run_in_background"] = json!(true);
    }
    if hook == "PostToolUse" {
        input["tool_response"] = json!({"stdout": "", "stderr": "", "interrupted": false,
            "isImage": false, "noOutputExpected": false});
        input["duration_ms"] = json!(28);
    }
    input.to_string()
}

/// The command `plan` gives for the check `fmt` of the tests' clone.
fn fmt_check() -> String {
    tool_call::tests::World::command(tool_call::tests::LIST, "fmt", None)
}

/// A clone in the test's home, and `s1`'s `SessionStart` hook
/// observation naming it, taken by its MCP server as its session
/// binding; its transcript holds `transcript` bytes.
fn bound_clone(p: &mut Process, transcript: &str) -> PathBuf {
    let repo = tool_call::tests::clone_in(p.dir.path());
    fs::write(transcript_path(p, "s1"), transcript).unwrap();
    let start = json!({
        "session_id": "s1",
        "transcript_path": transcript_path(p, "s1"),
        "cwd": repo,
        "hook_event_name": "SessionStart",
        "source": "startup",
    })
    .to_string();
    hook(p, "SessionStart", |_| start);
    store(p).take_bindings(crate::tests::HARNESS).unwrap();
    repo
}

/// The worktree matches the store holds, with the offset of each.
fn matches_held(p: &Process) -> Vec<(store::WorktreeMatch, Option<u64>)> {
    held(p)
        .into_iter()
        .filter_map(|h| Some((h.observation.worktree_match?, h.observation.offset)))
        .collect()
}

#[test]
fn a_bash_call_that_is_no_planned_checks_records_nothing_and_writes_nothing() {
    let mut p = Process::new();
    let listed = fmt_check();
    for (hook_name, command) in [
        ("PreToolUse", "cargo fmt".to_owned()),
        ("PostToolUse", "echo hi".to_owned()),
        ("PreToolUse", format!("{listed} && rm -rf /")),
    ] {
        let ran = hook(&mut p, hook_name, |_| tool_call(hook_name, &command, false));

        assert_eq!(ran, (EXIT_OK, String::new(), String::new()), "{command}");
    }
    assert!(
        !p.parinn_home().join("store.db").exists(),
        "no store opened"
    );
    assert_eq!(entries(&p), Vec::new());
    assert_eq!(markers(&p), Vec::<String>::new());
}

#[test]
fn a_planned_checks_call_records_a_worktree_match_before_and_after_it() {
    let mut p = Process::new();
    let repo = bound_clone(&mut p, "0123456789");
    let head = tool_call::tests::git(p.dir.path(), &repo, &["rev-parse", "HEAD"]);
    let tree = tool_call::tests::git(p.dir.path(), &repo, &["rev-parse", "HEAD^{tree}"]);

    let before = hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), false)
    });
    fs::write(transcript_path(&p, "s1"), "0123456789abc").unwrap();
    fs::write(repo.join("src/lib.rs"), "changed").unwrap();
    let after = hook(&mut p, "PostToolUse", |_| {
        tool_call("PostToolUse", &fmt_check(), false)
    });

    for ran in [before, after] {
        assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    }
    let found = |side, state| store::WorktreeMatch {
        tool_use_id: "toolu_1".into(),
        side,
        commit_id: Some(head.clone()),
        tree_id: Some(tree.clone()),
        state,
    };
    assert_eq!(
        matches_held(&p),
        [
            (
                found(store::Side::Before, store::WorktreeMatchState::Matches),
                Some(10)
            ),
            (
                found(store::Side::After, store::WorktreeMatchState::Differs),
                Some(13)
            ),
        ]
    );
    let held = held(&p);
    let o = &held.last().unwrap().observation;
    assert_eq!(
        (
            o.hook.as_str(),
            o.harness_session.as_str(),
            o.cwd.as_str(),
            o.prompt_id.as_ref()
        ),
        ("PostToolUse", "s1", "", None),
        "the harness session alone, and no command"
    );
    let paths: Vec<_> = held
        .iter()
        .filter(|h| h.observation.worktree_match.is_some())
        .map(|h| {
            (
                h.observation.transcript_path.as_str(),
                h.observation.cwd.as_str(),
            )
        })
        .collect();
    assert_eq!(
        paths,
        [("", ""), ("", "")],
        "a tool call's row keeps no path"
    );
    assert!(
        !stored(&p).contains(&fmt_check()) && !stored(&p).contains("cargo fmt"),
        "the command is never kept"
    );
    assert_eq!(entries(&p), Vec::new());
    assert_eq!(markers(&p), Vec::<String>::new());
}

#[test]
fn a_planned_checks_call_with_no_session_binding_is_unknown_before_and_after_it() {
    let mut p = Process::new();
    tool_call::tests::clone_in(p.dir.path());

    for hook_name in ["PreToolUse", "PostToolUse"] {
        let ran = hook(&mut p, hook_name, |_| {
            tool_call(hook_name, &fmt_check(), false)
        });

        assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    }
    let held = matches_held(&p);
    let sides: Vec<_> = held.iter().map(|(m, _)| m.side).collect();
    assert_eq!(sides, [store::Side::Before, store::Side::After]);
    for (m, offset) in &held {
        assert_eq!(
            (m.state, &m.commit_id, &m.tree_id, offset),
            (store::WorktreeMatchState::Unknown, &None, &None, &None),
            "no binding names its transcript"
        );
    }
    let why = (
        Some("worktree_match_unknown".into()),
        "worktree match unknown: no SessionStart hook observation an MCP server took names the worktree".into(),
    );
    assert_eq!(entries(&p), [why.clone(), why]);
}

#[test]
fn a_planned_checks_call_in_the_background_is_unknown_before_and_after_it() {
    let mut p = Process::new();
    tool_call::tests::clone_in(p.dir.path());
    bound_clone_again(&mut p);

    for hook_name in ["PreToolUse", "PostToolUse"] {
        let ran = hook(&mut p, hook_name, |_| {
            tool_call(hook_name, &fmt_check(), true)
        });

        assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    }
    let held = matches_held(&p);
    let sides: Vec<_> = held.iter().map(|(m, _)| m.side).collect();
    assert_eq!(sides, [store::Side::Before, store::Side::After]);
    for (m, _) in &held {
        assert_eq!(
            (m.state, &m.commit_id, &m.tree_id),
            (store::WorktreeMatchState::Unknown, &None, &None)
        );
    }
    let why = (
        Some("worktree_match_unknown".into()),
        "worktree match unknown: the call runs in the background".into(),
    );
    assert_eq!(entries(&p), [why.clone(), why]);
}

/// Binds `s1` to the clone already in the test's home.
fn bound_clone_again(p: &mut Process) {
    let repo = p.dir.path().join("w").join("app");
    let start = json!({
        "session_id": "s1",
        "transcript_path": transcript_path(p, "s1"),
        "cwd": repo,
        "hook_event_name": "SessionStart",
        "source": "startup",
    })
    .to_string();
    hook(p, "SessionStart", |_| start);
    store(p).take_bindings(crate::tests::HARNESS).unwrap();
}

#[test]
fn a_list_path_that_leaves_the_repository_is_audited_and_records_nothing() {
    let mut p = Process::new();
    bound_clone(&mut p, "");
    let command = fmt_check().replace(".parinn/checks", "../../etc/checks");

    let ran = hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &command, false)
    });

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(matches_held(&p), Vec::new());
    assert_eq!(
        entries(&p),
        [(
            Some("path_outside_allowed_roots".into()),
            "list of checks path outside the repository".into()
        )]
    );
}

#[test]
fn a_store_that_cannot_hold_the_match_is_audited_and_the_hook_still_answers_empty() {
    for (break_it, detail) in [
        (
            "DROP TABLE hook_observations",
            "taken SessionStart hook observation could not be read",
        ),
        (
            "CREATE VIEW worktree_matches AS SELECT 0 AS observation, NULL AS tool_use_id, \
             NULL AS side, NULL AS commit_id, NULL AS tree_id, NULL AS state WHERE 0",
            "worktree match could not be held",
        ),
    ] {
        let mut p = Process::new();
        bound_clone(&mut p, "");
        rusqlite::Connection::open(p.parinn_home().join("store.db"))
            .unwrap()
            .execute_batch(break_it)
            .unwrap();

        let ran = hook(&mut p, "PreToolUse", |_| {
            tool_call("PreToolUse", &fmt_check(), false)
        });

        assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
        assert_eq!(entries(&p), [(Some("hook_failed".into()), detail.into())]);
    }
}

#[test]
fn a_tool_call_handler_that_panics_or_meets_bad_input_writes_nothing_and_exits_0() {
    let mut p = Process::new();
    p.hook_panics = true;
    let panicked = hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), false)
    });
    p.hook_panics = false;
    let malformed = hook(&mut p, "PostToolUse", |_| "not json".to_owned());
    let invalid = hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), false).replace("toolu_1", "toolu/1")
    });

    for ran in [panicked, malformed, invalid] {
        assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    }
    let counters: Vec<Option<String>> = entries(&p).into_iter().map(|(c, _)| c).collect();
    assert_eq!(
        counters,
        [
            Some("hook_panicked".into()),
            Some("hook_rejected".into()),
            Some("hook_input_rejected".into())
        ]
    );
}
