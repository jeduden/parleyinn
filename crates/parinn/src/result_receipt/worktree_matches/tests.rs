use std::path::{Path, PathBuf};

use record::digest::Digest;
use record::id::{Address, Seq};
use serde_json::json;
use store::{Observation, Side, WorktreeMatchState};

use super::*;
use crate::result_receipt::check_events::{Moment, Stamp};
use crate::tests::{DEV, HARNESS, Process};

const COMMIT: &str = "1111111111111111111111111111111111111111";
const TREE: &str = "2222222222222222222222222222222222222222";

fn writer(name: &[u8]) -> WriterId {
    WriterId::parse(&Digest::of(&[name]).to_hex()).unwrap()
}

/// The stamp of second `s` past ten.
fn at(s: u64) -> Option<Stamp> {
    Stamp::parse(&format!("2026-11-29T10:{:02}:{:02}Z", s / 60, s % 60))
}

fn moment(seq: u64) -> Moment {
    Moment {
        seq: Seq::new(seq).unwrap(),
        at: at(seq),
    }
}

/// Call `id`, the line `call` of its run, answered by line `result`,
/// each stamped at the second its seq names.
fn call(id: &str, call: u64, result: Option<u64>) -> CallInterval {
    CallInterval {
        tool_use_id: id.to_owned(),
        called: moment(call),
        answered: result.map(moment),
        background: false,
    }
}

/// The check `c` of run `main`, called at line 10 and answered at 20.
fn check() -> CheckEvents {
    CheckEvents {
        call: Address::new(writer(b"main"), Seq::new(10).unwrap()),
        passed: true,
        ran: call("c", 10, Some(20)),
    }
}

fn found(side: Side, state: WorktreeMatchState, commit: &str, tree: &str) -> WorktreeMatch {
    WorktreeMatch {
        tool_use_id: "c".to_owned(),
        side,
        commit_id: Some(commit.to_owned()),
        tree_id: Some(tree.to_owned()),
        state,
    }
}

fn matches(side: Side) -> WorktreeMatch {
    found(side, WorktreeMatchState::Matches, COMMIT, TREE)
}

/// A record in which run `main`, in worktree `/w/app`, made the check
/// and a sibling run `sib` in the same worktree and a run `far` in
/// another made the calls given, and the check's call has `found`.
fn recorded(found: Vec<WorktreeMatch>, own: Vec<CallInterval>, sib: Vec<CallInterval>) -> Recorded {
    let run = |worktree: &str, calls| Run {
        worktree: Some(PathBuf::from(worktree)),
        calls,
    };
    let mut own_calls = vec![check().ran];
    own_calls.extend(own);
    Recorded {
        matches: BTreeMap::from([((writer(b"main"), "c".to_owned()), found)]),
        runs: BTreeMap::from([
            (writer(b"main"), run("/w/app", own_calls)),
            (writer(b"sib"), run("/w/app", sib)),
            (writer(b"far"), run("/w/other", vec![call("f", 15, None)])),
        ]),
    }
}

/// The tree `record` binds the check's result to.
fn tree_of(record: &Recorded) -> Option<String> {
    record.tree(&check(), COMMIT, TREE)
}

fn both() -> Vec<WorktreeMatch> {
    vec![matches(Side::Before), matches(Side::After)]
}

#[test]
fn one_match_each_side_on_the_commit_s_tree_with_nothing_beside_it_binds_the_tree() {
    let beside_not = vec![call("a", 2, Some(9)), call("b", 21, Some(22))];
    let record = recorded(both(), beside_not.clone(), beside_not);

    assert_eq!(tree_of(&record), Some(TREE.to_owned()));
    assert_eq!(record.tree(&check(), COMMIT, &TREE.replace('2', "3")), None);
    assert_eq!(record.tree(&check(), &COMMIT.replace('1', "3"), TREE), None);
}

#[test]
fn without_exactly_one_match_each_side_both_saying_matches_the_result_is_unbound() {
    let other = TREE.replace('2', "3");
    let unknown = |side| found(side, WorktreeMatchState::Unknown, COMMIT, TREE);
    let differs = |side| found(side, WorktreeMatchState::Differs, COMMIT, TREE);
    let unread = |side| WorktreeMatch {
        commit_id: None,
        tree_id: None,
        ..matches(side)
    };
    for found in [
        vec![],
        vec![matches(Side::Before)],
        vec![matches(Side::After)],
        vec![
            matches(Side::Before),
            matches(Side::Before),
            matches(Side::After),
        ],
        vec![
            matches(Side::Before),
            matches(Side::After),
            matches(Side::After),
        ],
        vec![matches(Side::Before), differs(Side::After)],
        vec![unknown(Side::Before), matches(Side::After)],
        vec![
            matches(Side::Before),
            found(Side::After, WorktreeMatchState::Matches, COMMIT, &other),
        ],
        vec![
            found(Side::Before, WorktreeMatchState::Matches, &other, TREE),
            matches(Side::After),
        ],
        vec![unread(Side::Before), matches(Side::After)],
    ] {
        let record = recorded(found.clone(), vec![], vec![]);
        assert_eq!(tree_of(&record), None, "{found:?}");
    }
}

#[test]
fn a_check_run_in_the_background_is_never_bound() {
    let record = recorded(both(), vec![], vec![]);
    let mut background = check();
    background.ran.background = true;

    assert_eq!(record.tree(&background, COMMIT, TREE), None);
}

#[test]
fn a_check_of_a_run_not_read_or_another_run_s_tool_use_id_is_never_bound() {
    let mut record = recorded(both(), vec![], vec![]);
    let mut elsewhere = check();
    elsewhere.call.writer = writer(b"sib");
    assert_eq!(record.tree(&elsewhere, COMMIT, TREE), None);

    record.runs.remove(&writer(b"main"));
    assert_eq!(tree_of(&record), None);
}

#[test]
fn another_call_of_the_same_run_beside_the_check_in_its_log_unbinds_it() {
    let mut same_line = call("p", 10, Some(11));
    same_line.called = check().ran.called;
    let mut background = call("g", 3, Some(4));
    background.background = true;
    for beside in [
        same_line,
        call("a", 5, Some(10)),
        call("a", 5, Some(15)),
        call("a", 5, Some(25)),
        call("a", 12, Some(14)),
        call("a", 20, Some(21)),
        call("a", 5, None),
        background,
        call("c", 12, Some(13)),
    ] {
        let record = recorded(both(), vec![beside.clone()], vec![]);
        assert_eq!(tree_of(&record), None, "{beside:?}");
    }
}

#[test]
fn a_call_of_a_run_that_may_share_the_worktree_beside_the_check_in_time_unbinds_it() {
    let unstamped = |mut c: CallInterval| {
        c.called.at = None;
        c
    };
    let mut background = call("g", 3, Some(4));
    background.background = true;
    for beside in [
        call("s", 5, Some(10)),
        call("s", 12, Some(14)),
        call("s", 20, Some(30)),
        call("s", 5, None),
        background,
        unstamped(call("s", 3, Some(12))),
    ] {
        let record = recorded(both(), vec![], vec![beside.clone()]);
        assert_eq!(tree_of(&record), None, "{beside:?}");
    }
    let mut unstamped_end = call("s", 3, Some(4));
    unstamped_end.answered = Some(Moment {
        seq: Seq::new(4).unwrap(),
        at: None,
    });
    let record = recorded(both(), vec![], vec![unstamped_end]);
    assert_eq!(tree_of(&record), None, "an end not stamped runs on");
    let record = recorded(both(), vec![], vec![unstamped(call("s", 3, Some(4)))]);
    assert_eq!(
        tree_of(&record),
        Some(TREE.to_owned()),
        "a call that ended before the check began ran apart, its start or not"
    );
}

#[test]
fn the_same_call_recorded_by_another_run_and_a_call_in_another_worktree_never_unbind() {
    let record = recorded(both(), vec![], vec![call("c", 12, Some(14))]);

    assert_eq!(tree_of(&record), Some(TREE.to_owned()));
}

#[test]
fn a_check_whose_own_lines_are_not_stamped_is_beside_every_call_of_a_sibling_run() {
    let record = recorded(both(), vec![], vec![call("s", 1, Some(2))]);
    let mut unstamped = check();
    unstamped.ran.called.at = None;
    assert_eq!(record.tree(&unstamped, COMMIT, TREE), None);

    let mut unanswered_at = check();
    unanswered_at.ran.answered = Some(Moment {
        seq: Seq::new(20).unwrap(),
        at: None,
    });
    let record = recorded(both(), vec![], vec![call("s", 30, Some(31))]);
    assert_eq!(record.tree(&unanswered_at, COMMIT, TREE), None);
}

#[test]
fn a_run_shares_a_worktree_unless_both_worktrees_were_found_and_differ() {
    for (a, b, shared) in [
        (Some("/w/app"), Some("/w/app"), true),
        (Some("/w/app"), Some("/w/app/sub"), false),
        (Some("/w/app"), Some("/w/other"), false),
        (Some("/w/app"), None, true),
        (None, Some("/w/app"), true),
        (None, None, true),
    ] {
        assert_eq!(
            may_share(a.map(Path::new), b.map(Path::new)),
            shared,
            "{a:?} {b:?}"
        );
    }
    let mut record = recorded(both(), vec![], vec![]);
    record.runs.get_mut(&writer(b"far")).unwrap().worktree = None;
    assert_eq!(tree_of(&record), None, "a run in a worktree not known");
}

#[test]
fn a_hook_observation_is_read_as_a_worktree_match_of_its_run_and_tool_call() {
    let run = writer(b"main").to_string();
    let content = json!({"hook": "PreToolUse", "run": run, "tool_use_id": "c",
        "side": "before", "commit_id": COMMIT, "tree_id": TREE, "state": "matches"});
    let key = (writer(b"main"), "c".to_owned());
    assert_eq!(
        worktree_matches(&content),
        [(key.clone(), matches(Side::Before))]
    );

    let unread = json!({"run": run, "tool_use_id": "c", "side": "x", "state": "x"});
    let sideless = json!({"run": run, "tool_use_id": "c", "commit_id": COMMIT,
        "tree_id": TREE, "state": "matches"});
    let unknown = |side| WorktreeMatch {
        tool_use_id: "c".to_owned(),
        side,
        commit_id: None,
        tree_id: None,
        state: WorktreeMatchState::Unknown,
    };
    assert_eq!(
        worktree_matches(&unread),
        [
            (key.clone(), unknown(Side::Before)),
            (key.clone(), unknown(Side::After))
        ]
    );
    let on_both = worktree_matches(&sideless);
    assert!(
        on_both
            .iter()
            .all(|(_, m)| m.state == WorktreeMatchState::Unknown),
        "one observation of no side never binds: {on_both:?}"
    );
    let record = Recorded {
        matches: BTreeMap::from([(key, on_both.into_iter().map(|(_, m)| m).collect())]),
        ..recorded(vec![], vec![], vec![])
    };
    assert_eq!(tree_of(&record), None);
    for none in [
        json!({"hook": "SessionStart", "run": run}),
        json!({"run": "x", "tool_use_id": "c", "side": "before"}),
        json!({"tool_use_id": "c", "side": "before"}),
    ] {
        assert_eq!(worktree_matches(&none), [], "{none}");
    }
}

/// A hook observation of harness session `session` in worktree `cwd`.
fn observation(
    session: &str,
    hook: &str,
    cwd: &str,
    matched: Option<WorktreeMatch>,
) -> Observation {
    Observation {
        hook: hook.to_owned(),
        harness_session: session.to_owned(),
        transcript_path: "/w/t.jsonl".to_owned(),
        cwd: cwd.to_owned(),
        offset: None,
        source: (hook == "SessionStart").then(|| "startup".to_owned()),
        prompt_id: None,
        attended: false,
        ancestry: None,
        harness: Some(HARNESS),
        at: 0,
        worktree_match: matched,
    }
}

/// Holds in `p`'s store, before harness session `session` is ingested,
/// its session binding in worktree `cwd`, taken by its MCP server, and
/// each worktree match of `matched`, as its hook handlers would.
pub(crate) fn hold(p: &Process, session: &str, cwd: &str, matched: &[WorktreeMatch]) {
    let home = administration::home::Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&p.parinn_home().join("store.db")).unwrap();
    store
        .hold_observation(&observation(session, "SessionStart", cwd, None), None)
        .unwrap();
    store.take_bindings(HARNESS).unwrap();
    for m in matched {
        let hook = match m.side {
            Side::Before => "PreToolUse",
            Side::After => "PostToolUse",
        };
        store
            .hold_observation(&observation(session, hook, cwd, Some(m.clone())), None)
            .unwrap();
    }
}

#[test]
fn the_record_s_worktree_matches_and_each_run_s_worktree_are_read_from_this_node_s_store() {
    let p = Process::new();
    hold(&p, "t", "/w/app", &both());
    let lines: String = testkit::transcript::pair(1, "ok")
        .unwrap()
        .iter()
        .map(|l| format!("{l}\n"))
        .collect();
    let path = p.transcript(&lines);
    let (code, _, err) = p.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    // A subagent's run of the same harness session shares its worktree.
    let subagent =
        crate::tests::transcript_in(&p, "p/t/subagents", "agent-x.jsonl", lines.as_bytes());
    let subagent = subagent.display().to_string();
    let (code, _, err) = p.invoke(&["ingest", "--path", &subagent], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let key = p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        key::signing::DeviceKey::fetch(home.key_store().as_ref(), &key::key_store::Entry::device())
            .unwrap()
            .public()
    });
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let runs = store.ingested_runs().unwrap();
    assert_eq!(runs.len(), 2);
    let run = runs.iter().find(|r| r.agent_id.is_none()).unwrap().writer;
    let sub = runs.iter().find(|r| r.agent_id.is_some()).unwrap().writer;
    let unknown = writer(b"no run");
    let calls = BTreeMap::from([(run, vec![]), (sub, vec![]), (unknown, vec![])]);

    let worktree = |cwd: &str| (cwd == "/w/app").then(|| PathBuf::from("/w/root"));
    let got = Recorded::read(&store, &key, calls.clone(), &worktree).unwrap();

    assert_eq!(
        got.matches,
        BTreeMap::from([((run, "c".to_owned()), both())])
    );
    assert_eq!(
        got.runs[&run].worktree.as_deref(),
        Some(Path::new("/w/root"))
    );
    assert_eq!(
        got.runs[&sub].worktree.as_deref(),
        Some(Path::new("/w/root"))
    );
    assert_eq!(got.runs[&unknown].worktree, None);
    let peer = key::signing::DeviceKey::from_seed(&"09".repeat(32)).unwrap();
    let elsewhere = Recorded::read(&store, &peer.public(), calls, &worktree).unwrap();
    assert_eq!(
        elsewhere.matches,
        BTreeMap::new(),
        "another node's device seat"
    );
    let device = KeySet::load(&store, &key).unwrap().device_writer().unwrap();
    drop(store);
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .execute(
            "UPDATE events SET provenance = 'nonsense' WHERE writer = ?1",
            [device.to_string()],
        )
        .unwrap();
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    assert!(
        Recorded::read(&store, &key, BTreeMap::new(), &worktree).is_err(),
        "a device seat's log that does not read fails the read"
    );
}

#[test]
fn a_worktree_is_found_through_symbolic_links_from_any_directory_inside_it() {
    let dir = testkit::TempDir::new().unwrap();
    let top = std::fs::canonicalize(dir.path()).unwrap();
    let repo = top.join("repo");
    for sub in [".git", "src", "docs"] {
        std::fs::create_dir_all(repo.join(sub)).unwrap();
    }
    std::fs::create_dir_all(top.join("plain")).unwrap();
    std::os::unix::fs::symlink(&repo, top.join("alias")).unwrap();
    let found = |cwd: &Path| worktree_root(&cwd.display().to_string(), Some(&top));

    for cwd in [
        repo.clone(),
        repo.join("src"),
        repo.join("docs"),
        top.join("alias/src"),
    ] {
        assert_eq!(found(&cwd), Some(repo.clone()), "{cwd:?}");
    }
    assert_eq!(
        found(&top.join("plain")),
        None,
        "no repository below the ceiling"
    );
    assert_eq!(
        found(&top.join("gone")),
        None,
        "a cwd that does not resolve"
    );
}
