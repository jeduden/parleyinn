use record::digest::Digest;
use record::id::{Address, Seq};
use serde_json::json;
use store::{Observation, Side, WorktreeMatchState};

use super::*;
use crate::result_receipt::check_events::{LinePlace, TranscriptTimestamp};
use crate::tests::{DEV, HARNESS, Process};

const COMMIT: &str = "1111111111111111111111111111111111111111";
const TREE: &str = "2222222222222222222222222222222222222222";

fn writer(name: &[u8]) -> WriterId {
    WriterId::parse(&Digest::of(&[name]).to_hex()).unwrap()
}

/// The transcript timestamp of second `s` past ten.
fn at(s: u64) -> Option<TranscriptTimestamp> {
    TranscriptTimestamp::parse(&format!("2026-11-29T10:{:02}:{:02}Z", s / 60, s % 60))
}

fn moment(seq: u64) -> LinePlace {
    LinePlace {
        seq: Seq::new(seq).unwrap(),
        transcript_timestamp: at(seq),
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

/// A record in which run `main` made the check and another run `sib`
/// made the calls given, and the check's call has `found`.
fn recorded(found: Vec<WorktreeMatch>, own: Vec<CallInterval>, sib: Vec<CallInterval>) -> Recorded {
    let mut own_calls = vec![check().ran];
    own_calls.extend(own);
    Recorded {
        matches: BTreeMap::from([((writer(b"main"), "c".to_owned()), found)]),
        runs: BTreeMap::from([(writer(b"main"), own_calls), (writer(b"sib"), sib)]),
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
fn a_call_of_any_other_run_of_this_node_beside_the_check_in_time_unbinds_it() {
    let unstamped = |mut c: CallInterval| {
        c.called.transcript_timestamp = None;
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
    unstamped_end.answered = Some(LinePlace {
        seq: Seq::new(4).unwrap(),
        transcript_timestamp: None,
    });
    let record = recorded(both(), vec![], vec![unstamped_end]);
    assert_eq!(tree_of(&record), None, "an end not stamped runs on");
    let record = recorded(both(), vec![], vec![unstamped(call("s", 3, Some(4)))]);
    assert_eq!(
        tree_of(&record),
        Some(TREE.to_owned()),
        "a call that ended before the check began ran apart, its start or not"
    );
    let record = recorded(both(), vec![], vec![call("s", 21, None)]);
    assert_eq!(
        tree_of(&record),
        Some(TREE.to_owned()),
        "a call called after the check's result ran apart, answered or not"
    );
}

#[test]
fn a_call_of_another_run_with_the_check_s_tool_use_id_still_unbinds_it() {
    let record = recorded(both(), vec![], vec![call("c", 12, Some(14))]);

    assert_eq!(tree_of(&record), None, "a tool-use id is no run's");
}

#[test]
fn a_check_whose_own_lines_are_not_stamped_is_beside_every_call_of_a_sibling_run() {
    let record = recorded(both(), vec![], vec![call("s", 1, Some(2))]);
    let mut unstamped = check();
    unstamped.ran.called.transcript_timestamp = None;
    assert_eq!(record.tree(&unstamped, COMMIT, TREE), None);

    let mut unanswered_at = check();
    unanswered_at.ran.answered = Some(LinePlace {
        seq: Seq::new(20).unwrap(),
        transcript_timestamp: None,
    });
    let record = recorded(both(), vec![], vec![call("s", 30, Some(31))]);
    assert_eq!(record.tree(&unanswered_at, COMMIT, TREE), None);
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
    let unknown_on = |side| found(side, WorktreeMatchState::Unknown, COMMIT, TREE);
    assert_eq!(
        on_both,
        [
            (key.clone(), unknown_on(Side::Before)),
            (key.clone(), unknown_on(Side::After))
        ],
        "one observation of no side never binds"
    );
    for state in [None, Some("x"), Some("Matches")] {
        let mut stateless = content.clone();
        match state {
            Some(s) => stateless["state"] = json!(s),
            None => drop(stateless.as_object_mut().unwrap().remove("state")),
        }
        assert_eq!(
            worktree_matches(&stateless),
            [(key.clone(), unknown_on(Side::Before))],
            "a state that is missing or does not read is unknown: {state:?}"
        );
    }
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
/// its session binding in `cwd`, taken by its MCP server, and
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
fn the_record_s_worktree_matches_are_read_from_this_node_s_device_seat() {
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
    let key = p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        key::signing::DeviceKey::fetch(home.key_store().as_ref(), &key::key_store::Entry::device())
            .unwrap()
            .public()
    });
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let run = store.ingested_runs().unwrap()[0].writer;
    let calls = BTreeMap::from([(run, vec![call("c", 1, Some(2))])]);

    let got = Recorded::read(&store, &key, calls.clone()).unwrap();

    assert_eq!(
        got,
        Recorded {
            matches: BTreeMap::from([((run, "c".to_owned()), both())]),
            runs: calls.clone(),
        }
    );
    let peer = key::signing::DeviceKey::from_seed(&"09".repeat(32)).unwrap();
    let elsewhere = Recorded::read(&store, &peer.public(), calls).unwrap();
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
        Recorded::read(&store, &key, BTreeMap::new()).is_err(),
        "a device seat's log that does not read fails the read"
    );
}
