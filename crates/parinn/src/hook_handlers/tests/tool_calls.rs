//! The tool call hooks' handlers through `parinn hook` (REC-27, §9.1):
//! a planned check's `Bash` call records its worktree matches, any other
//! call records nothing, and no path writes to the agent.

use super::super::tool_call;
use super::*;

/// A `Bash` tool call's hook input of `hook` in Claude Code 2.1.296's
/// recorded shape (2.1.337's for `PostToolUseFailure`), in harness
/// session `s1`, running `command`. Its `cwd` names a directory the
/// handler must not read.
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
    if hook == "PostToolUseFailure" {
        input["error"] = json!("Exit code 3 FAILURE-TEXT");
        input["is_interrupt"] = json!(false);
        input["duration_ms"] = json!(11);
    }
    input.to_string()
}

/// The command `plan` gives for the check `fmt` of the tests' list.
fn fmt_check() -> String {
    tool_call::tests::command(tool_call::tests::LIST, "fmt", None)
}

/// The hook input of `hook` for a planned check's `Bash` call, as
/// [`tool_call`] makes one.
pub(super) fn planned_check(hook: &str) -> String {
    tool_call(hook, &fmt_check(), false)
}

/// A clone at `w/app` in the test's home whose default branch has no
/// commit yet, so it holds no list of checks, made with no `git`; and
/// `s1`'s `SessionStart` hook observation naming it, taken by its MCP
/// server as its session binding; its transcript holds `transcript`
/// bytes. The git-driven cases are the integration test
/// `tool_call_worktree_match`'s.
pub(super) fn bound_clone(p: &mut Process, transcript: &str) -> PathBuf {
    let repo = p.dir.path().join("w").join("app");
    let git_dir = repo.join(".git");
    fs::create_dir_all(git_dir.join("refs").join("heads")).unwrap();
    fs::create_dir_all(git_dir.join("objects")).unwrap();
    fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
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
        ("PostToolUseFailure", "exit 3".to_owned()),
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
fn a_subagents_planned_check_holds_its_agent_id_and_never_its_agent_type() {
    let mut p = Process::new();
    bound_clone(&mut p, "0123456789");

    let ran = hook(&mut p, "PreToolUse", |_| {
        let mut input: serde_json::Value =
            serde_json::from_str(&tool_call("PreToolUse", &fmt_check(), false)).unwrap();
        input["agent_id"] = json!("a666d62ff58fed26d");
        input["agent_type"] = json!("general-purpose");
        input.to_string()
    });

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    let held = matches_held(&p);
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].0.agent_id.as_deref(), Some("a666d62ff58fed26d"));
    assert!(!format!("{:?}", held).contains("general-purpose"));
}

/// The audit entry of a worktree match the clone's default branch,
/// holding no list of checks, leaves unknown.
fn no_list() -> (Option<String>, String) {
    (
        Some("worktree_match_unknown".into()),
        "worktree match unknown: the default branch holds no list of checks at its path".into(),
    )
}

#[test]
fn a_planned_checks_call_records_its_worktree_match_before_and_after_it_keeping_no_path() {
    let mut p = Process::new();
    let repo = bound_clone(&mut p, "0123456789");

    let before = hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), false)
    });
    fs::write(transcript_path(&p, "s1"), "0123456789abc").unwrap();
    fs::write(repo.join("changed"), "changed").unwrap();
    let after = hook(&mut p, "PostToolUse", |_| {
        tool_call("PostToolUse", &fmt_check(), false)
    });

    for ran in [before, after] {
        assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    }
    let found = |side| store::WorktreeMatch {
        tool_use_id: "toolu_1".into(),
        side,
        commit_id: None,
        tree_id: None,
        state: store::WorktreeMatchState::Unknown,
        agent_id: None,
    };
    assert_eq!(
        matches_held(&p),
        [
            (found(store::Side::Before), Some(10)),
            (found(store::Side::After), Some(13)),
        ],
        "each at its transcript's ingest marker"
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
    assert_eq!(entries(&p), [no_list(), no_list()]);
    assert_eq!(markers(&p), Vec::<String>::new());
}

#[test]
fn a_planned_checks_failed_call_records_its_worktree_match_after_it_and_never_the_failure() {
    let mut p = Process::new();
    bound_clone(&mut p, "0123456789");

    let after = hook(&mut p, "PostToolUseFailure", |_| {
        tool_call("PostToolUseFailure", &fmt_check(), false)
    });

    assert_eq!(after, (EXIT_OK, String::new(), String::new()));
    let held = matches_held(&p);
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(
        (held[0].0.side, held[0].0.tool_use_id.as_str()),
        (store::Side::After, "toolu_1")
    );
    let observed = self::held(&p);
    assert_eq!(
        observed.last().unwrap().observation.hook,
        "PostToolUseFailure"
    );
    assert!(
        !stored(&p).contains("FAILURE-TEXT"),
        "the failure's text is never kept"
    );
    assert_eq!(entries(&p), [no_list()]);
}

#[test]
fn a_planned_checks_call_with_no_session_binding_is_unknown_before_and_after_it() {
    let mut p = Process::new();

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
    // Each with the store error's cause, redacted (ENG-04, ENG-05).
    for (break_it, detail) in [
        (
            "DROP TABLE hook_observations",
            "taken session binding could not be read: \
             the_store:_no_such_table:_hook_observations",
        ),
        (
            "CREATE VIEW worktree_matches AS SELECT 0 AS observation, NULL AS tool_use_id, \
             NULL AS side, NULL AS commit_id, NULL AS tree_id, NULL AS state WHERE 0",
            "worktree match could not be held: \
             the_store:_cannot_modify_worktree_matches_because_it_is_a_view",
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
        let failed = (Some("hook_failed".into()), detail.to_owned());
        let decided = !detail.starts_with("taken");
        assert_eq!(
            entries(&p),
            [decided.then(no_list), Some(failed)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>(),
            "{detail}"
        );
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

/// Starts the node of the test's home, as `parinn ingest` would, and
/// gives its device key.
fn started(p: &Process) -> key::signing::DeviceKey {
    let home = administration::home::Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    administration::node::Node::open(&home, &mut store, &mut key::random::OsEntropy).unwrap();
    key::signing::DeviceKey::fetch(home.key_store().as_ref(), &key::key_store::Entry::device())
        .unwrap()
}

/// LANE-02's keyed digest of the worktree at `repo` under `device`.
fn digest_of(device: &key::signing::DeviceKey, repo: &Path) -> store::WorktreeDigest {
    store::WorktreeDigest {
        digest: administration::repository::worktree_digest_of(
            &administration::repository::device_name_secret(device),
            &fs::canonicalize(repo).unwrap(),
        ),
        key: device.public().fingerprint().to_hex(),
    }
}

#[test]
fn a_start_observation_and_a_planned_checks_match_keep_their_worktrees_digest() {
    let mut p = Process::new();
    let device = started(&p);
    let repo = bound_clone(&mut p, "0123456789");

    hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), false)
    });

    let held = held(&p);
    let start = held
        .iter()
        .find(|h| h.observation.hook == "SessionStart")
        .unwrap();
    let before = held
        .iter()
        .find(|h| h.observation.hook == "PreToolUse")
        .unwrap();
    let digest = Some(digest_of(&device, &repo));
    assert_eq!(start.observation.worktree_digest, digest);
    assert_eq!(before.observation.worktree_digest, digest);
    assert!(!format!("{:?}", before.observation).contains("w/app"));
}

#[test]
fn with_no_device_key_or_no_worktree_an_observation_keeps_no_worktree_digest() {
    let mut p = Process::new();
    bound_clone(&mut p, "");
    hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), false)
    });
    assert!(
        held(&p)
            .iter()
            .all(|h| h.observation.worktree_digest.is_none())
    );

    let mut p = Process::new();
    started(&p);
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let start = held(&p).pop().unwrap().observation;
    assert_eq!(
        (start.hook.as_str(), start.worktree_digest),
        ("SessionStart", None)
    );
}

#[test]
fn a_device_key_that_does_not_read_leaves_each_digest_unkept_counted_and_audited() {
    let mut p = Process::new();
    started(&p);
    fs::write(p.parinn_home().join("keys").join("device.key"), "not a key").unwrap();
    bound_clone(&mut p, "0123456789");

    hook(&mut p, "PreToolUse", |_| {
        tool_call("PreToolUse", &fmt_check(), false)
    });

    assert!(
        held(&p)
            .iter()
            .all(|h| h.observation.worktree_digest.is_none())
    );
    let unkept: Vec<_> = entries(&p)
        .into_iter()
        .filter(|(counter, _)| counter.as_deref() == Some("worktree_digest_not_kept"))
        .collect();
    let why = "worktree digest not kept: the device key could not be read".to_owned();
    assert_eq!(
        unkept,
        [
            (Some("worktree_digest_not_kept".to_owned()), why.clone()),
            (Some("worktree_digest_not_kept".to_owned()), why)
        ]
    );
}

#[test]
fn a_worktree_read_that_fails_or_times_out_is_audited_and_a_missing_one_is_not() {
    let io = |kind| repository::Error::Io {
        context: "worktree",
        source: io::Error::from(kind),
    };

    assert_eq!(
        super::super::unread_worktree(&repository::Error::Deadline),
        Some((
            Kind::TimedOut,
            "worktree digest not kept: the worktree was not read within the hook budget"
        ))
    );
    assert_eq!(
        super::super::unread_worktree(&io(io::ErrorKind::PermissionDenied)),
        Some((
            Kind::Failed,
            "worktree digest not kept: the worktree could not be read"
        ))
    );
    assert_eq!(
        super::super::unread_worktree(&io(io::ErrorKind::NotFound)),
        None
    );
}

#[test]
fn a_device_key_read_that_does_not_end_in_time_or_does_not_read_is_audited() {
    use std::sync::mpsc::RecvTimeoutError;
    let keyed = super::super::keyed;

    assert_eq!(
        keyed(Err(RecvTimeoutError::Timeout)).err(),
        Some((
            Kind::TimedOut,
            "worktree digest not kept: the device key was not read within the hook budget"
        ))
    );
    for unread in [
        Err(RecvTimeoutError::Disconnected),
        Ok(super::super::Keyed::Unread),
    ] {
        assert_eq!(
            keyed(unread).err(),
            Some((
                Kind::Failed,
                "worktree digest not kept: the device key could not be read"
            ))
        );
    }
    assert!(matches!(keyed(Ok(super::super::Keyed::NoKey)), Ok(None)));
}

#[test]
fn a_read_stops_the_write_margin_before_the_hook_budget_ends() {
    let job = |write_margin| Job {
        hook: Hook::PreToolUse,
        text: String::new(),
        home: None,
        os_home: None,
        now: NOW,
        attended: false,
        ancestry: || None,
        panics: false,
        hangs: false,
        user_git_config: None,
        deadline: now_instant() + Duration::from_secs(60),
        write_margin,
    };
    let p = Process::new();
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let sources = Sources {
        configuration: p.dir.path().join("configuration.toml"),
        repository: None,
        managed: p.dir.path().join("managed"),
        running: configuration::source::OsUser::Known(u32::MAX),
    };
    let expired = |job: &Job| Recording::new(job, &home, &sources).reading_deadline()();

    assert!(!expired(&job(WRITE_MARGIN)));
    assert!(expired(&job(Duration::from_secs(61))));
}
