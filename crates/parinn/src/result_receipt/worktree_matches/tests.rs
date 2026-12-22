use record::digest::Digest;
use record::id::{Address, Seq};
use serde_json::json;
use store::{Observation, Side, WorktreeMatchState};

use super::*;
use crate::tests::{DEV, HARNESS, Process};

const COMMIT: &str = "1111111111111111111111111111111111111111";
const TREE: &str = "2222222222222222222222222222222222222222";

fn writer(name: &[u8]) -> WriterId {
    WriterId::parse(&Digest::of(&[name]).to_hex()).unwrap()
}

fn moment(seq: u64) -> Seq {
    Seq::new(seq).unwrap()
}

/// Call `id`, the line `call` of its run, answered by line `result`.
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
        agent_id: None,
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
        ..Recorded::default()
    }
}

/// The tree `record` binds the check's result to, or why it is unbound.
fn tree_of(record: &Recorded) -> Result<String, Unbound> {
    record.binding().tree(&check(), COMMIT, TREE)
}

fn both() -> Vec<WorktreeMatch> {
    vec![matches(Side::Before), matches(Side::After)]
}

#[test]
fn one_match_each_side_on_the_commit_s_tree_with_nothing_beside_it_binds_the_tree() {
    let beside_not = vec![call("a", 2, Some(9)), call("b", 21, Some(22))];
    let record = recorded(both(), beside_not, vec![]);

    assert_eq!(tree_of(&record), Ok(TREE.to_owned()));
    assert_eq!(
        record
            .binding()
            .tree(&check(), COMMIT, &TREE.replace('2', "3")),
        Err(Unbound::NoMatch)
    );
    assert_eq!(
        record
            .binding()
            .tree(&check(), &COMMIT.replace('1', "3"), TREE),
        Err(Unbound::NoMatch)
    );
}

#[test]
fn a_clean_run_on_another_commit_s_tree_is_bound_there_never_here() {
    let other = |commit: &str, tree: &str| {
        let on = |side| found(side, WorktreeMatchState::Matches, commit, tree);
        vec![on(Side::Before), on(Side::After)]
    };
    let (commit, tree) = (COMMIT.replace('1', "3"), TREE.replace('2', "3"));
    for found in [
        other(&commit, &tree),
        other(COMMIT, &tree),
        other(&commit, TREE),
    ] {
        let record = recorded(found.clone(), vec![], vec![]);
        assert!(
            record.binding().elsewhere(&check(), COMMIT, TREE),
            "{found:?}"
        );
        assert_eq!(tree_of(&record), Err(Unbound::NoMatch), "{found:?}");
    }
    let here = recorded(both(), vec![], vec![]);
    assert!(!here.binding().elsewhere(&check(), COMMIT, TREE));
    let mixed = vec![
        matches(Side::Before),
        found(Side::After, WorktreeMatchState::Matches, COMMIT, &tree),
    ];
    for unbound in [
        recorded(mixed, vec![], vec![]),
        recorded(other(COMMIT, &tree), vec![call("a", 12, Some(14))], vec![]),
        recorded(other(COMMIT, &tree), vec![], vec![call("s", 1, Some(2))]),
    ] {
        assert!(
            !unbound.binding().elsewhere(&check(), COMMIT, TREE),
            "a run the record does not bind anywhere may still be a claim: {unbound:?}"
        );
    }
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
        assert_eq!(tree_of(&record), Err(Unbound::NoMatch), "{found:?}");
    }
}

#[test]
fn worktree_matches_for_another_tool_use_id_of_the_run_never_bind_the_check() {
    let record = recorded(both(), vec![], vec![]);
    let mut other = check();
    other.ran.tool_use_id = "d".to_owned();

    assert_eq!(
        record.binding().tree(&other, COMMIT, TREE),
        Err(Unbound::NoMatch)
    );
}

#[test]
fn a_check_run_in_the_background_is_never_bound() {
    let record = recorded(both(), vec![], vec![]);
    let mut background = check();
    background.ran.background = true;

    assert_eq!(
        record.binding().tree(&background, COMMIT, TREE),
        Err(Unbound::Background)
    );
}

#[test]
fn a_check_of_a_run_not_read_or_another_run_s_tool_use_id_is_never_bound() {
    let mut record = recorded(both(), vec![], vec![]);
    let mut elsewhere = check();
    elsewhere.call.writer = writer(b"sib");
    assert_eq!(
        record.binding().tree(&elsewhere, COMMIT, TREE),
        Err(Unbound::NoMatch)
    );

    record.runs.remove(&writer(b"main"));
    assert_eq!(tree_of(&record), Err(Unbound::RunNotRead));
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
        assert_eq!(
            tree_of(&record),
            Err(Unbound::BesideInItsRun {
                call: beside.called
            }),
            "{beside:?}"
        );
    }
}

#[test]
fn a_call_of_any_other_run_of_this_node_unbinds_it_wherever_it_lies() {
    let mut background = call("g", 3, Some(4));
    background.background = true;
    for other in [
        call("s", 1, Some(2)),
        call("s", 5, Some(10)),
        call("s", 12, Some(14)),
        call("s", 20, Some(30)),
        call("s", 30, Some(31)),
        call("s", 5, None),
        call("c", 12, Some(14)),
        background,
    ] {
        let record = recorded(both(), vec![], vec![other.clone()]);
        assert_eq!(
            tree_of(&record),
            Err(Unbound::AnotherRun {
                run: writer(b"sib")
            }),
            "nothing in the record orders it against the check: {other:?}"
        );
    }
}

#[test]
fn another_run_that_made_no_tool_call_leaves_the_check_bound() {
    let record = recorded(both(), vec![], vec![]);
    assert!(record.runs[&writer(b"sib")].is_empty());

    assert_eq!(tree_of(&record), Ok(TREE.to_owned()));
}

#[test]
fn a_run_blocking_a_check_is_named_beside_a_call_of_its_own_run() {
    let beside = vec![call("a", 12, Some(14))];
    let record = recorded(both(), beside.clone(), vec![call("s", 1, Some(2))]);
    assert_eq!(
        tree_of(&record),
        Err(Unbound::AnotherRun {
            run: writer(b"sib")
        })
    );

    assert_eq!(
        tree_of(&recorded(both(), beside, vec![])),
        Err(Unbound::BesideInItsRun { call: moment(12) }),
        "with no other run, its own run's call is named"
    );
}

#[test]
fn its_own_run_is_named_while_a_call_it_ran_in_the_background_runs_on() {
    let mut background = call("q", 3, Some(4));
    background.background = true;
    let record = recorded(both(), vec![background], vec![]);

    assert_eq!(
        tree_of(&named(record, started("there"))),
        Err(Unbound::StillRunning {
            run: writer(b"main")
        })
    );
}

#[test]
fn a_call_beside_the_check_answered_before_its_own_line_runs_on() {
    let record = recorded(both(), vec![call("a", 12, Some(5))], vec![]);

    assert_eq!(
        tree_of(&record),
        Err(Unbound::BesideInItsRun { call: moment(12) }),
        "no answer comes before its call"
    );
}

#[test]
fn the_other_run_named_is_never_the_check_s_own_whatever_their_order() {
    for other in [b"aaa" as &[u8], b"zzz"] {
        let record = Recorded {
            matches: BTreeMap::from([((writer(b"main"), "c".to_owned()), both())]),
            runs: BTreeMap::from([
                (writer(b"main"), vec![check().ran]),
                (writer(other), vec![call("s", 1, Some(2))]),
            ]),
            ..Recorded::default()
        };

        assert_eq!(
            record.binding().tree(&check(), COMMIT, TREE),
            Err(Unbound::AnotherRun { run: writer(other) })
        );
    }
}

#[test]
fn each_reason_a_result_is_unbound_says_why_and_names_what_it_can() {
    let sib = writer(b"sib");
    let reasons = [
        (Unbound::Background, None),
        (Unbound::NoMatch, None),
        (Unbound::RunNotRead, None),
        (
            Unbound::BesideInItsRun { call: moment(3) },
            Some("its run's tool call at seq 3".to_owned()),
        ),
        (Unbound::AnotherRun { run: sib }, Some(format!("run {sib}"))),
        (Unbound::NotIngested, None),
        (Unbound::ObservationPending, None),
    ];
    let details: std::collections::BTreeSet<_> = reasons.iter().map(|(u, _)| u.detail()).collect();
    assert_eq!(details.len(), reasons.len(), "each says its own why");
    for (unbound, names) in reasons {
        assert_eq!(unbound.names(), names, "{unbound:?}");
        assert_eq!(
            unbound.occurrence("fmt"),
            Occurrence::Keyed {
                kind: Kind::Rejected,
                counter: Counter::ResultReceiptUnbound,
                operation: "result-receipt make",
                detail: unbound.detail(),
                key: "fmt",
            }
        );
    }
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
        agent_id: None,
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
    assert_eq!(tree_of(&record), Err(Unbound::NoMatch));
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
        hook_order: None,
        worktree_digest: None,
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

    let got = Recorded::read(&store, &key, calls.clone(), Lines::default()).unwrap();

    assert_eq!(
        (got.matches, got.runs),
        (
            BTreeMap::from([((run, "c".to_owned()), both())]),
            calls.clone()
        )
    );
    let peer = key::signing::DeviceKey::from_seed(&"09".repeat(32)).unwrap();
    let elsewhere = Recorded::read(&store, &peer.public(), calls, Lines::default()).unwrap();
    assert_eq!(
        elsewhere.matches,
        BTreeMap::new(),
        "another node's device seat"
    );
    let device = DeviceKeys::load(&store, &key)
        .unwrap()
        .device_writer()
        .unwrap();
    drop(store);
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .execute(
            "UPDATE events SET provenance = 'nonsense' WHERE writer = ?1 AND kind = 'hook_observation'",
            [device.to_string()],
        )
        .unwrap();
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let err = Recorded::read(&store, &key, BTreeMap::new(), Lines::default()).unwrap_err();
    assert!(
        matches!(err, StoreError::Corrupt { .. }),
        "a device seat's log that does not read fails the read: {err}"
    );
    let err = seat_events(
        &store,
        device,
        &Lines::default().agents(),
        &mut Seen::default(),
    )
    .unwrap_err();
    assert!(
        matches!(err, StoreError::Corrupt { .. }),
        "its hook observations that do not read fail the read, never read as no match: {err}"
    );
}

/// Whether `call` and the check `ran` meet in their run's log, each from
/// its call's line to the line that answered it, one that runs on never
/// ending: one by one, as REC-27 says.
fn meets(call: &CallInterval, ran: &CallInterval) -> bool {
    let ends_at_or_after = |c: &CallInterval, at: Seq| {
        c.background
            || c.answered
                .filter(|&end| end > c.called)
                .is_none_or(|end| end >= at)
    };
    ends_at_or_after(ran, call.called) && ends_at_or_after(call, ran.called)
}

/// Every call of the grid: each call and answer among a few lines, in
/// the background or not.
fn grid(id: &str) -> Vec<CallInterval> {
    let mut all = Vec::new();
    for called in [5, 10, 12, 20, 25] {
        for answered in [
            None,
            Some(4),
            Some(9),
            Some(10),
            Some(15),
            Some(20),
            Some(30),
        ] {
            for background in [false, true] {
                all.push(CallInterval {
                    tool_use_id: id.to_owned(),
                    called: moment(called),
                    answered: answered.map(moment),
                    background,
                });
            }
        }
    }
    all
}

#[test]
fn the_index_decides_each_call_of_the_check_s_run_as_their_lines_do_one_by_one() {
    let mut calls = grid("o");
    calls.extend(grid("c"));
    for one in &calls {
        for other in [&calls[0], &calls[27], &calls[77], one] {
            let record = recorded(both(), vec![one.clone(), other.clone()], vec![]);
            let the_check =
                |c: &CallInterval| c.called == check().ran.called && c.tool_use_id == "c";
            let beside: Vec<Seq> = [one, other]
                .into_iter()
                .filter(|c| !the_check(c) && meets(c, &check().ran))
                .map(|c| c.called)
                .collect();

            match tree_of(&record) {
                Ok(tree) => assert!(beside.is_empty() && tree == TREE, "{one:?} {other:?}"),
                Err(Unbound::BesideInItsRun { call }) => assert!(
                    beside.contains(&call),
                    "it names a call beside the check: {call} {one:?} {other:?}"
                ),
                Err(why) => panic!("{why:?} for {one:?} {other:?}"),
            }
        }
    }
}

#[test]
fn a_check_answered_before_its_own_call_is_never_bound() {
    let mut early = check();
    early.ran.answered = Some(moment(5));
    let record = Recorded {
        matches: BTreeMap::from([((writer(b"main"), "c".to_owned()), both())]),
        runs: BTreeMap::from([(writer(b"main"), vec![early.ran.clone()])]),
        ..Recorded::default()
    };

    assert_eq!(
        record.binding().tree(&early, COMMIT, TREE),
        Err(Unbound::BesideInItsRun { call: moment(10) }),
        "it names its own line"
    );
}

#[test]
fn a_check_not_answered_runs_on_past_every_later_call_of_its_run() {
    let mut open = check();
    open.ran.answered = None;
    let record = |later: Vec<CallInterval>| {
        let mut calls = vec![open.ran.clone()];
        calls.extend(later);
        Recorded {
            matches: BTreeMap::from([((writer(b"main"), "c".to_owned()), both())]),
            runs: BTreeMap::from([(writer(b"main"), calls)]),
            ..Recorded::default()
        }
    };

    assert_eq!(
        record(vec![call("a", 2, Some(3))])
            .binding()
            .tree(&open, COMMIT, TREE),
        Ok(TREE.to_owned())
    );
    assert_eq!(
        record(vec![call("a", 99, Some(100))])
            .binding()
            .tree(&open, COMMIT, TREE),
        Err(Unbound::BesideInItsRun { call: moment(99) })
    );
}

fn run_id(session: &str, agent: Option<&str>) -> RunId {
    (session.to_owned(), agent.map(str::to_owned))
}

fn digest(d: &str) -> WorktreeDigest {
    WorktreeDigest {
        digest: d.to_owned(),
        key: "k".to_owned(),
    }
}

/// `record` with run `main` named harness session "s"'s main run and
/// `sib` harness session "t"'s, REC-29's record built from it beside
/// `observed`, and the check's matches at hook orders 5 and 7, both in
/// the worktree whose digest is "here".
fn named(record: Recorded, observed: Observed) -> Recorded {
    let lines = Lines {
        named: BTreeMap::from([
            (writer(b"main"), run_id("s", None)),
            (writer(b"sib"), run_id("t", None)),
        ]),
        claims: BTreeMap::new(),
        continued: Default::default(),
        unread: Vec::new(),
    };
    let links = links::record(&record.runs, &lines, observed);
    let kept = |order| (Some(order), Some(digest("here")));
    Recorded {
        kept: BTreeMap::from([(
            (writer(b"main"), "c".to_owned()),
            vec![(Side::Before, kept(5)), (Side::After, kept(7))],
        )]),
        named: lines.named,
        links,
        ..record
    }
}

/// What harness session "t" was observed doing: started in the
/// worktree whose digest is `started_in`, at hook order 1.
fn started(started_in: &str) -> Observed {
    let mut observed = Observed::default();
    observed.add(
        EventKind::HookObservation,
        &json!({"hook": "SessionStart", "harness_session": "t", "hook_order": 1,
            "worktree_digest": started_in, "digest_key": "k"}),
    );
    observed
}

#[test]
fn a_named_run_s_check_is_bound_when_rec_29_shows_each_other_run_apart() {
    let sib = vec![call("x", 1, Some(2))];
    let elsewhere = named(recorded(both(), vec![], sib.clone()), started("there"));
    assert_eq!(tree_of(&elsewhere), Ok(TREE.to_owned()));

    let here = named(recorded(both(), vec![], sib), started("here"));
    assert_eq!(
        tree_of(&here),
        Err(Unbound::AnotherRun {
            run: writer(b"sib")
        })
    );
}

#[test]
fn a_background_call_with_no_completion_event_leaves_it_unbound_as_still_running() {
    let mut background = call("q", 1, Some(2));
    background.background = true;
    let record = named(recorded(both(), vec![], vec![background]), started("there"));

    let unbound = tree_of(&record).unwrap_err();

    assert_eq!(
        unbound,
        Unbound::StillRunning {
            run: writer(b"sib")
        }
    );
    assert_eq!(
        unbound.detail(),
        "a tool call run in the background has no completion event"
    );
    assert_eq!(unbound.names(), Some(format!("run {}", writer(b"sib"))));
}

#[test]
fn a_background_call_of_its_run_ends_at_its_completion_event() {
    let mut background = call("q", 3, Some(4));
    background.background = true;
    let ended = |at: u64| {
        let mut observed = started("there");
        let line = Address::new(writer(b"main"), moment(at)).to_string();
        observed.add(
            EventKind::CompletionEvent,
            &json!({"event": line, "tool_use_id": "q"}),
        );
        named(recorded(both(), vec![background.clone()], vec![]), observed)
    };

    assert_eq!(tree_of(&ended(6)), Ok(TREE.to_owned()));
    assert_eq!(
        tree_of(&ended(12)),
        Err(Unbound::BesideInItsRun { call: moment(3) })
    );
}

#[test]
fn a_subagent_s_worktree_match_is_keyed_to_the_run_its_agent_id_names() {
    let lines = Lines {
        named: BTreeMap::from([(writer(b"sub"), run_id("s", Some("a")))]),
        claims: BTreeMap::new(),
        continued: Default::default(),
        unread: Vec::new(),
    };
    let main = writer(b"main").to_string();
    let content = |agent: &str| {
        json!({"hook": "PreToolUse", "harness_session": "s", "run": main, "tool_use_id": "c",
            "side": "before", "state": "matches", "commit_id": COMMIT, "tree_id": TREE,
            "agent_id": agent, "hook_order": 4, "worktree_digest": "here", "digest_key": "k"})
    };
    let mut seen = Seen::default();

    seen.add(EventKind::HookObservation, &content("a"), &lines.agents());
    seen.add(EventKind::HookObservation, &content("b"), &lines.agents());

    let key = (writer(b"sub"), "c".to_owned());
    assert_eq!(
        seen.matches,
        BTreeMap::from([(
            key.clone(),
            vec![WorktreeMatch {
                agent_id: Some("a".to_owned()),
                ..matches(Side::Before)
            }]
        )])
    );
    assert_eq!(
        seen.kept,
        BTreeMap::from([(key, vec![(Side::Before, (Some(4), Some(digest("here"))))])])
    );
}

#[test]
fn a_run_rec_29_blocks_is_named_by_a_writer_other_than_the_check_s() {
    let (own, other) = (writer(b"main"), writer(b"sib"));
    let blocked = |writers: Vec<WriterId>, still_running| Between {
        run: run_id("s", None),
        writers,
        still_running,
    };

    assert_eq!(
        Unbound::between(&blocked(vec![own, other], false), own),
        Unbound::AnotherRun { run: other }
    );
    assert_eq!(
        Unbound::between(&blocked(vec![own], true), own),
        Unbound::StillRunning { run: own }
    );
    assert_eq!(
        Unbound::between(&blocked(vec![], false), own),
        Unbound::AnotherRun { run: own }
    );
}

#[test]
fn a_subagent_s_worktree_match_with_no_harness_session_is_left_out() {
    let lines = Lines {
        named: BTreeMap::from([(writer(b"sub"), run_id("s", Some("a")))]),
        claims: BTreeMap::new(),
        continued: Default::default(),
        unread: Vec::new(),
    };
    let mut seen = Seen::default();

    seen.add(
        EventKind::HookObservation,
        &json!({"run": writer(b"main").to_string(), "tool_use_id": "c", "side": "before",
            "state": "matches", "agent_id": "a"}),
        &lines.agents(),
    );

    assert_eq!(seen.matches, BTreeMap::new());
    assert_eq!(seen.kept, BTreeMap::new());
}

#[test]
fn matches_keeping_two_digests_show_no_other_session_in_another_worktree() {
    let sib = vec![call("x", 1, Some(2))];
    let mut record = named(recorded(both(), vec![], sib), started("there"));
    record.kept.insert(
        (writer(b"main"), "c".to_owned()),
        vec![
            (Side::Before, (Some(5), Some(digest("here")))),
            (Side::After, (Some(7), Some(digest("moved")))),
        ],
    );

    assert_eq!(
        tree_of(&record),
        Err(Unbound::AnotherRun {
            run: writer(b"sib")
        })
    );
}

#[test]
fn a_worktree_match_that_names_no_run_or_no_one_run_is_counted_as_unread() {
    let lines = Lines::default();
    let mut seen = Seen::default();

    seen.add(
        EventKind::HookObservation,
        &json!({"hook": "PreToolUse", "tool_use_id": "c", "side": "before"}),
        &lines.agents(),
    );
    seen.add(
        EventKind::HookObservation,
        &json!({"hook": "PreToolUse", "harness_session": "s", "run": writer(b"main").to_string(),
            "tool_use_id": "c", "side": "before", "agent_id": "a"}),
        &lines.agents(),
    );
    seen.add(
        EventKind::HookObservation,
        &json!({"hook": "UserPromptSubmit", "harness_session": "s"}),
        &lines.agents(),
    );

    assert_eq!(
        seen.unread,
        [
            "a worktree match names no run or tool call",
            "a worktree match's agent id names no one run",
        ]
    );
    assert_eq!(seen.matches, BTreeMap::new());
}

#[test]
fn a_check_side_keeping_two_hook_orders_orders_nothing() {
    let sib = vec![call("x", 1, Some(2))];
    let mut record = named(recorded(both(), vec![], sib), started("there"));
    let kept = |order| (Some(order), Some(digest("here")));
    record.kept.insert(
        (writer(b"main"), "c".to_owned()),
        vec![
            (Side::Before, kept(5)),
            (Side::Before, kept(6)),
            (Side::After, kept(7)),
        ],
    );

    assert_eq!(
        tree_of(&record),
        Err(Unbound::AnotherRun {
            run: writer(b"sib")
        })
    );
}

#[test]
fn a_completion_event_is_read_as_one_and_never_as_a_worktree_match() {
    let mut seen = Seen::default();
    let line = Address::new(writer(b"main"), moment(4)).to_string();

    seen.add(
        EventKind::CompletionEvent,
        &json!({"event": line, "tool_use_id": "c", "side": "before"}),
        &Lines::default().agents(),
    );

    assert_eq!(seen.matches, BTreeMap::new());
    assert!(seen.unread.is_empty());
    assert_eq!(seen.observed.completions.len(), 1);
}

#[test]
fn a_completion_event_at_or_before_its_call_s_own_line_never_ends_it() {
    let at = |n| Seq::new(n).unwrap();
    let background = CallInterval {
        background: true,
        ..call("bg", 5, Some(6))
    };

    for completed in [None, Some(at(4)), Some(at(5))] {
        assert_eq!(End::of(&background, completed), End::Never, "{completed:?}");
    }
    assert_eq!(End::of(&background, Some(at(7))), End::At(at(7)));
}

#[test]
fn a_worktree_match_s_hook_order_or_digest_that_does_not_read_is_counted() {
    let mut seen = Seen::default();
    let main = writer(b"main").to_string();

    seen.add(
        EventKind::HookObservation,
        &json!({"run": main, "tool_use_id": "c", "side": "before", "state": "matches",
            "hook_order": "7", "worktree_digest": "d", "digest_key": "k"}),
        &Lines::default().agents(),
    );
    seen.add(
        EventKind::HookObservation,
        &json!({"run": main, "tool_use_id": "c", "side": "after", "state": "matches",
            "hook_order": 8, "worktree_digest": "d"}),
        &Lines::default().agents(),
    );
    seen.add(
        EventKind::HookObservation,
        &json!({"run": main, "tool_use_id": "e", "side": "after", "state": "matches"}),
        &Lines::default().agents(),
    );

    assert_eq!(
        seen.unread,
        [
            "a worktree match's hook order does not read",
            "a worktree match's worktree digest does not read",
        ]
    );
    let kept = &seen.kept[&(writer(b"main"), "c".to_owned())];
    assert_eq!(kept[0].1.0, None);
    assert_eq!(kept[1].1, (Some(8), None));
}

#[test]
fn a_replaced_key_s_device_seat_is_read_after_a_node_identity_change() {
    let mut p = Process::new();
    let id = p.dir.path().join("machine-id");
    std::fs::write(&id, "first").unwrap();
    p.node_identity = Some(id.clone());
    hold(&p, "t", "/w/app", &both());
    let lines: String = testkit::transcript::pair(1, "ok")
        .unwrap()
        .iter()
        .map(|l| format!("{l}\n"))
        .collect();
    let path = p.transcript(&lines);
    let (code, _, err) = p.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let run = store.ingested_runs().unwrap()[0].writer;
    drop(store);
    std::fs::write(&id, "second").unwrap();
    let (code, _, err) = p.invoke(&["counter", "ack"], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let key = p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        key::signing::DeviceKey::fetch(home.key_store().as_ref(), &key::key_store::Entry::device())
            .unwrap()
            .public()
    });
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let calls = BTreeMap::from([(run, vec![call("c", 1, Some(2))])]);

    let got = Recorded::read(&store, &key, calls, Lines::default()).unwrap();

    assert_eq!(
        got.matches,
        BTreeMap::from([((run, "c".to_owned()), both())])
    );
}
