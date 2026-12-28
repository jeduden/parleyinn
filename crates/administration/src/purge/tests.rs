use super::*;
use crate::act::{Act, Class, event};
use crate::home::Home;
use crate::node_identity::IdentitySource;
use key::random::OsEntropy;
use serde_json::json;
use std::mem::MaybeUninit;
use store::{Position, Reinstate, StoredSeat};
use testkit::TempDir;

fn seq(n: u64) -> Seq {
    Seq::new(n).unwrap()
}

struct Fixture {
    dir: TempDir,
    home: Home,
    store: Store,
    node: Node,
    ingest: StoredSeat,
}

fn line(n: u8, kind: EventKind) -> NewEvent {
    NewEvent {
        kind,
        provenance: Provenance::Web,
        content: json!({"text": format!("line {n}")}),
        commitment_key: CommitmentKey::from_bytes([n; 32]),
        transcript_timestamp: None,
    }
}

/// A node with an ingest seat holding four lines, the third a repeat
/// reference.
fn fixture() -> Fixture {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("machine-id"), "first").unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![dir.path().join("machine-id")]));
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let ingest = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    store
        .append(
            ingest.writer,
            &[
                line(1, EventKind::TranscriptLine),
                line(2, EventKind::UnparsedLine),
                line(3, EventKind::RepeatReference),
                line(4, EventKind::TranscriptLine),
            ],
        )
        .unwrap();

    Fixture {
        dir,
        home,
        store,
        node,
        ingest,
    }
}

impl Fixture {
    fn plan(&self, first: u64, last: u64) -> Planned {
        plan(
            &self.store,
            self.ingest.writer,
            seq(first),
            seq(last),
            &Reason::Purged,
        )
        .unwrap()
    }
}

fn ready(planned: Planned) -> Plan {
    match planned {
        Planned::Ready(plan) => *plan,
        Planned::Refused(why) => panic!("refused: {why:?}"),
    }
}

#[test]
fn a_range_of_content_is_planned_with_its_tombstone() {
    let f = fixture();

    let plan = ready(f.plan(1, 2));

    assert_eq!(
        plan.erase,
        Erase {
            writer: f.ingest.writer,
            first: seq(1),
            last: seq(2)
        }
    );
    assert_eq!(plan.held, 2);
    let t = &plan.tombstone;
    assert_eq!((t.first, t.last, t.count), (seq(1), seq(2), 2));
    assert_eq!((t.reason.as_str(), t.policy.as_deref()), ("purged", None));
    let held = f.store.log(f.ingest.writer).unwrap();
    let hex: Vec<String> = held[..2]
        .iter()
        .map(|s| s.link.header.commitment.to_string())
        .collect();
    assert_eq!(t.commitments, commitments_digest(&hex));
}

#[test]
fn a_range_is_cut_to_the_events_there_are() {
    let f = fixture();

    let plan = ready(f.plan(4, 900));

    assert_eq!(
        (plan.tombstone.first, plan.tombstone.last),
        (seq(4), seq(4))
    );
    assert!(matches!(f.plan(9, 12), Planned::Refused(r) if r == [Refusal::NothingHeld]));
}

#[test]
fn a_retention_policy_is_named_in_the_tombstone() {
    let f = fixture();
    let reason = Reason::Retention {
        policy: "retention_policy.*.web".to_owned(),
    };

    let plan = ready(plan(&f.store, f.ingest.writer, seq(1), seq(1), &reason).unwrap());

    assert_eq!(plan.tombstone.reason, "retention");
    assert_eq!(
        plan.tombstone.policy.as_deref(),
        Some("retention_policy.*.web")
    );
    assert_eq!(
        Tombstone::from_value(&plan.tombstone.to_value()),
        Some(plan.tombstone)
    );
}

#[test]
fn a_range_holding_an_event_a_purge_keeps_is_refused_naming_it() {
    let f = fixture();

    let Planned::Refused(why) = f.plan(2, 4) else {
        panic!("planned");
    };

    assert_eq!(
        why,
        [Refusal::Kept {
            address: Address::new(f.ingest.writer, seq(3)),
            kind: EventKind::RepeatReference
        }]
    );
    assert_eq!(
        why[0].to_string(),
        format!(
            "{}:3 is a repeat_reference event, which a purge keeps: the key set or room state derives from it",
            f.ingest.writer
        )
    );
    let device = f.node.device_writer();
    let Planned::Refused(keys) = plan(&f.store, device, seq(1), seq(2), &Reason::Purged).unwrap()
    else {
        panic!("a device seat's key events are purged");
    };
    assert_eq!(keys.len(), 2);
}

#[test]
fn a_range_already_purged_holds_nothing_more() {
    let mut f = fixture();
    let plan = ready(f.plan(1, 2));
    carry_out(
        &mut f.store,
        &f.node,
        std::slice::from_ref(&plan),
        None,
        &mut OsEntropy,
    )
    .unwrap();

    assert!(matches!(f.plan(1, 2), Planned::Refused(r) if r == [Refusal::NothingHeld]));
    assert!(
        matches!(f.plan(1, 2), Planned::Refused(r) if r[0].detail() == "refused: the range holds no event")
    );
}

#[test]
fn a_run_with_lines_past_its_ingest_marker_or_held_observations_is_refused() {
    let mut f = fixture();
    f.store
        .add_run(&store::IngestedRun {
            writer: f.ingest.writer,
            path: "/t/a.jsonl".to_owned(),
            harness_session: "s".to_owned(),
            agent_id: None,
        })
        .unwrap();
    assert!(
        matches!(f.plan(1, 1), Planned::Ready(_)),
        "no marker, no pending ingest"
    );
    let source = f.store.start_generation("/t/a.jsonl", "/t").unwrap();
    let mut position = Position::start();
    position.seen = 10;
    f.store.advance(source.id, &position).unwrap();

    let Planned::Refused(why) = f.plan(1, 1) else {
        panic!("planned");
    };
    assert_eq!(
        why,
        [Refusal::PendingIngest {
            writer: f.ingest.writer
        }]
    );
    assert_eq!(
        why[0].to_string(),
        format!(
            "writer {} has a pending ingest marker: run parinn ingest to bring its run in first",
            f.ingest.writer
        )
    );

    position.offset = 10;
    f.store.advance(source.id, &position).unwrap();
    assert!(matches!(f.plan(1, 1), Planned::Ready(_)));
    f.store
        .hold_observation(
            &store::Observation {
                hook: "SessionStart".to_owned(),
                harness_session: "s".to_owned(),
                transcript_path: "/t/a.jsonl".to_owned(),
                cwd: "/w".to_owned(),
                offset: None,
                source: None,
                prompt_id: None,
                attended: false,
                ancestry: None,
                harness: None,
                at: 1,
                hook_order: None,
                worktree_digest: None,
                worktree_match: None,
            },
            None,
        )
        .unwrap();
    assert!(
        matches!(f.plan(1, 1), Planned::Refused(r) if r[0].detail().ends_with("pending ingest marker"))
    );
}

#[test]
fn a_main_run_with_a_tool_calls_observation_still_held_is_refused() {
    for agent_id in [None, Some("a1".to_owned())] {
        let mut f = fixture();
        f.store
            .add_run(&store::IngestedRun {
                writer: f.ingest.writer,
                path: "/t/a.jsonl".to_owned(),
                harness_session: "s".to_owned(),
                agent_id: agent_id.clone(),
            })
            .unwrap();
        // A tool call's hook observation keeps no path (PRV-08): its
        // harness session names the main run it is ingested into.
        f.store
            .hold_observation(
                &store::Observation {
                    hook: "PreToolUse".to_owned(),
                    harness_session: "s".to_owned(),
                    transcript_path: String::new(),
                    cwd: String::new(),
                    offset: None,
                    source: None,
                    prompt_id: None,
                    attended: false,
                    ancestry: None,
                    harness: None,
                    at: 1,
                    hook_order: None,
                    worktree_digest: None,
                    worktree_match: None,
                },
                None,
            )
            .unwrap();

        let planned = f.plan(1, 1);

        assert_eq!(
            matches!(planned, Planned::Refused(r) if r[0].detail().ends_with("pending ingest marker")),
            agent_id.is_none(),
            "{agent_id:?}"
        );
    }
}

#[test]
fn a_tool_calls_observation_held_under_another_harness_session_leaves_the_purge_ready() {
    let mut f = fixture();
    f.store
        .add_run(&store::IngestedRun {
            writer: f.ingest.writer,
            path: "/t/a.jsonl".to_owned(),
            harness_session: "s".to_owned(),
            agent_id: None,
        })
        .unwrap();
    f.store
        .hold_observation(
            &store::Observation {
                hook: "PostToolUse".to_owned(),
                harness_session: "other".to_owned(),
                transcript_path: String::new(),
                cwd: String::new(),
                offset: None,
                source: None,
                prompt_id: None,
                attended: false,
                ancestry: None,
                harness: None,
                at: 1,
                hook_order: None,
                worktree_digest: None,
                worktree_match: Some(store::WorktreeMatch {
                    tool_use_id: "toolu_1".to_owned(),
                    side: store::Side::After,
                    commit_id: None,
                    tree_id: None,
                    state: store::WorktreeMatchState::Unknown,
                    agent_id: None,
                }),
            },
            None,
        )
        .unwrap();

    assert!(
        matches!(f.plan(1, 1), Planned::Ready(_)),
        "another run's held call is no pending ingest of this one"
    );
}

#[test]
fn a_purge_records_its_act_and_tombstone_and_erases_the_content() {
    let mut f = fixture();
    let plan = ready(f.plan(1, 2));
    let act = event(
        &Act::Purge {
            ranges: vec!["r".to_owned()],
            scope: None,
            reason: None,
        },
        &mut OsEntropy,
    )
    .unwrap();

    let done = carry_out(
        &mut f.store,
        &f.node,
        std::slice::from_ref(&plan),
        Some((act, Vec::new())),
        &mut OsEntropy,
    )
    .unwrap();

    assert_eq!(done.erased, 2);
    let device = f.node.device_writer();
    let act_at = done.act.unwrap();
    assert_eq!(act_at.writer, device);
    assert_eq!(
        done.tombstones[0],
        Address::new(device, act_at.seq.next().unwrap())
    );
    let tombstone = f.store.event(done.tombstones[0]).unwrap().unwrap();
    assert_eq!(tombstone.link.header.kind, EventKind::Tombstone);
    assert_eq!(tombstone.link.header.provenance, Provenance::Structural);
    assert_eq!(
        Tombstone::from_value(&tombstone.content.unwrap()),
        Some(plan.tombstone)
    );
    let log = f.store.log(f.ingest.writer).unwrap();
    assert!(log[0].content.is_none() && log[1].content.is_none());
    assert!(log[2].content.is_some());
}

#[test]
fn a_retention_purge_records_a_tombstone_and_no_act() {
    let mut f = fixture();
    let plan = ready(f.plan(1, 1));

    let done = carry_out(
        &mut f.store,
        &f.node,
        std::slice::from_ref(&plan),
        None,
        &mut OsEntropy,
    )
    .unwrap();

    assert_eq!(done.act, None);
    let kinds: Vec<EventKind> = f
        .store
        .log(f.node.device_writer())
        .unwrap()
        .iter()
        .map(|s| s.link.header.kind)
        .rev()
        .take(1)
        .collect();
    assert_eq!(kinds, [EventKind::Tombstone]);
}

#[test]
fn a_purge_that_cannot_draw_a_key_changes_nothing() {
    struct Dry;
    impl Entropy for Dry {
        fn fill<'b>(
            &mut self,
            _: &'b mut [MaybeUninit<u8>],
        ) -> Result<&'b mut [u8], key::KeyError> {
            Err(key::KeyError::Malformed("entropy".into()))
        }
    }
    let mut f = fixture();
    let plan = ready(f.plan(1, 1));

    assert!(
        carry_out(
            &mut f.store,
            &f.node,
            std::slice::from_ref(&plan),
            None,
            &mut Dry
        )
        .is_err()
    );
    assert!(f.store.log(f.ingest.writer).unwrap()[0].content.is_some());
}

#[test]
fn a_value_that_is_no_tombstone_is_none_and_one_covers_its_range_alone() {
    let f = fixture();
    let t = ready(f.plan(1, 2)).tombstone;
    let at = |n| Address::new(f.ingest.writer, seq(n));

    assert!(t.covers(at(1)) && t.covers(at(2)));
    assert!(!t.covers(at(3)));
    assert!(!t.covers(Address::new(f.node.device_writer(), seq(1))));
    for field in ["writer", "first", "last", "count", "reason", "commitments"] {
        let mut value = t.to_value();
        value.as_object_mut().unwrap().remove(field);
        assert_eq!(Tombstone::from_value(&value), None, "{field}");
    }
    let mut zero = t.to_value();
    zero["first"] = json!(0);
    assert_eq!(Tombstone::from_value(&zero), None);
    assert_eq!(Reason::Purged.as_str(), "purged");
}

#[test]
fn the_tombstones_of_a_device_seat_are_read_in_the_order_they_were_recorded() {
    let mut f = fixture();
    for (first, last) in [(1, 1), (4, 4)] {
        let plan = ready(f.plan(first, last));
        carry_out(
            &mut f.store,
            &f.node,
            std::slice::from_ref(&plan),
            None,
            &mut OsEntropy,
        )
        .unwrap();
    }
    f.store
        .append(
            f.node.device_writer(),
            &[NewEvent {
                content: json!({"not": "a tombstone"}),
                ..line(7, EventKind::Tombstone)
            }],
        )
        .unwrap();

    let found = recorded(&f.store, &[f.node.device_writer()]).unwrap();

    let ranges: Vec<(u64, u64)> = found
        .iter()
        .map(|t| (t.first.get(), t.last.get()))
        .collect();
    assert_eq!(ranges, [(1, 1), (4, 4)]);
    assert!(recorded(&f.store, &[f.ingest.writer]).unwrap().is_empty());
}

fn selected(f: &Fixture, scope: &Scope) -> Selection {
    match select(&f.store, scope).unwrap() {
        Selected::Ready(selection) => selection,
        Selected::Refused(why) => panic!("refused: {why:?}"),
    }
}

fn ranges(selection: &Selection) -> Vec<(u64, u64)> {
    selection
        .plans
        .iter()
        .map(|p| (p.erase.first.get(), p.erase.last.get()))
        .collect()
}

#[test]
fn a_writer_scope_splits_around_the_events_a_purge_keeps() {
    let f = fixture();

    let got = selected(&f, &Scope::Writer(f.ingest.writer));

    assert_eq!(ranges(&got), [(1, 2), (4, 4)]);
    assert_eq!(got.undated, 0);
    let kept = Refusal::Kept {
        address: Address::new(f.ingest.writer, seq(3)),
        kind: EventKind::RepeatReference,
    };
    assert_eq!(got.kept, [kept]);
}

#[test]
fn a_provenance_scope_takes_that_class_alone() {
    let mut f = fixture();
    let file = NewEvent {
        provenance: Provenance::File,
        ..line(5, EventKind::TranscriptLine)
    };
    f.store.append(f.ingest.writer, &[file]).unwrap();

    let got = selected(&f, &Scope::provenance("file").unwrap());

    assert_eq!(ranges(&got), [(5, 5)]);
    assert!(got.kept.is_empty());
}

#[test]
fn a_time_window_takes_what_is_dated_before_it_and_counts_the_undated() {
    let mut f = fixture();
    let stamped = |n: u8, at: &str| NewEvent {
        transcript_timestamp: Some(at.to_owned()),
        ..line(n, EventKind::TranscriptLine)
    };
    f.store
        .append(
            f.ingest.writer,
            &[
                stamped(5, "2025-12-31T23:59:59Z"),
                stamped(6, "2026-01-01T00:00:00Z"),
                stamped(7, "2026-01-01T00:30:00+01:00"),
            ],
        )
        .unwrap();

    let got = selected(&f, &Scope::before("2026-01-01").unwrap());

    assert_eq!(ranges(&got), [(5, 5), (7, 7)]);
    // Events 1, 2 and 4 hold content and no timestamp.
    assert_eq!(got.undated, 3);
}

#[test]
fn a_run_scope_takes_the_writers_of_the_runs_with_that_name_alone() {
    let f = fixture();

    let got = select(&f.store, &Scope::run("no-such-run").unwrap()).unwrap();

    assert_eq!(got, Selected::Refused(vec![Refusal::NothingSelected]));
}

#[test]
fn a_scope_with_nothing_left_to_erase_is_refused_naming_what_is_kept() {
    let mut f = fixture();
    let scope = Scope::Writer(f.ingest.writer);
    let first = selected(&f, &scope);
    carry_out(&mut f.store, &f.node, &first.plans, None, &mut OsEntropy).unwrap();

    let Selected::Refused(why) = select(&f.store, &scope).unwrap() else {
        panic!("the scope was selected again");
    };

    assert_eq!(why.len(), 2);
    assert!(matches!(why[0], Refusal::Kept { .. }));
    assert_eq!(why[1], Refusal::NothingSelected);
}

#[test]
fn a_purge_of_several_ranges_records_a_tombstone_for_each() {
    let mut f = fixture();
    let got = selected(&f, &Scope::Writer(f.ingest.writer));

    let done = carry_out(&mut f.store, &f.node, &got.plans, None, &mut OsEntropy).unwrap();

    assert_eq!((done.tombstones.len(), done.erased), (2, 3));
    let held = recorded(&f.store, &[f.node.device_writer()]).unwrap();
    assert_eq!(
        held,
        [
            got.plans[0].tombstone.clone(),
            got.plans[1].tombstone.clone()
        ]
    );
}

#[test]
fn a_scope_reads_its_values_as_a_quarantine_selector_does_and_says_them() {
    let writer = fixture().ingest.writer;
    for (scope, words) in [
        (Scope::run("r-1").unwrap(), "run r-1".to_owned()),
        (Scope::Writer(writer), format!("writer {writer}")),
        (
            Scope::before("2026-01-01").unwrap(),
            "before 2026-01-01".to_owned(),
        ),
        (
            Scope::provenance("web").unwrap(),
            "provenance web".to_owned(),
        ),
    ] {
        assert_eq!(scope.describe(), words);
    }
    assert!(Scope::run("a b").is_err());
    assert!(Scope::before("soon").is_err());
    assert!(Scope::provenance("gossip").is_err());
}

#[test]
fn a_scope_reads_back_from_its_words() {
    let f = fixture();
    let (writer, seat) = (f.ingest.writer, f.ingest.seat);
    for scope in [
        Scope::run("0d3f-a1/agent-7").unwrap(),
        Scope::Writer(writer),
        Scope::Room(f.node.personal_room()),
        Scope::Author(seat),
        Scope::before("2026-01-01T00:30:00+01:00").unwrap(),
        Scope::provenance("web").unwrap(),
        Scope::provenance("tool_result:Read the file").unwrap(),
    ] {
        assert_eq!(Scope::parse(&scope.describe()), Some(scope));
    }
    let short = &writer.to_string()[1..];
    for text in [
        "",
        "run",
        "run a b",
        "writer w",
        &format!("room {short}"),
        &format!("author {short}"),
        "before soon",
        "provenance gossip",
        "since 2026-01-01",
        &format!("range {writer}:1-2"),
    ] {
        assert_eq!(Scope::parse(text), None, "{text}");
    }
}

#[test]
fn a_writer_with_no_events_holds_nothing_to_select() {
    let f = fixture();
    let nobody = WriterId::parse(&"ab".repeat(32)).unwrap();

    let got = select(&f.store, &Scope::Writer(nobody)).unwrap();

    assert_eq!(got, Selected::Refused(vec![Refusal::NothingSelected]));
}

#[test]
fn a_pin_candidate_is_purged_and_a_repeat_reference_beside_it_kept() {
    let mut f = fixture();
    f.store
        .append(f.ingest.writer, &[line(5, EventKind::PinCandidate)])
        .unwrap();

    let got = selected(&f, &Scope::Writer(f.ingest.writer));
    carry_out(&mut f.store, &f.node, &got.plans, None, &mut OsEntropy).unwrap();

    assert_eq!(ranges(&got), [(1, 2), (4, 5)]);
    let log = f.store.log(f.ingest.writer).unwrap();
    let held: Vec<bool> = log.iter().map(|e| e.content.is_some()).collect();
    assert_eq!(held, [false, false, true, false, false]);
}

/// Records `act` in the node's device seat.
fn take(f: &mut Fixture, act: &Act) -> Address {
    let made = event(act, &mut OsEntropy).unwrap();
    let device = f.node.device_writer();

    f.store.append(device, &[made]).unwrap()[0]
}

fn pin_add(room: &str) -> Act {
    Act::PinAdd {
        room: room.to_owned(),
        pin_type: "constraint".to_owned(),
        priority: 1,
        text: "keep it small".to_owned(),
    }
}

fn quarantine(f: &Fixture) -> Act {
    Act::QuarantineAdd {
        selector: crate::quarantine::Selector::Writer(f.ingest.writer),
        reason: "poisoned page".to_owned(),
        class: Class::Cut,
    }
}

fn set_of(f: &Fixture) -> crate::quarantine::QuarantineSet {
    let devices = crate::quarantine::device_writers(&f.store, f.node.personal_room()).unwrap();

    crate::quarantine::QuarantineSet::load(&f.store, &devices).unwrap()
}

#[test]
fn a_room_scope_takes_every_writer_of_the_room_acts_included() {
    let mut f = fixture();
    let act = take(&mut f, &pin_add("r"));

    let got = selected(&f, &Scope::Room(f.node.personal_room()));

    let writers: Vec<WriterId> = got.plans.iter().map(|p| p.erase.writer).collect();
    assert!(writers.contains(&f.ingest.writer), "{writers:?}");
    assert!(
        got.plans
            .iter()
            .any(|p| p.tombstone.covers(act) && p.erase.writer == act.writer)
    );
}

#[test]
fn a_room_no_seat_is_in_holds_nothing() {
    let f = fixture();
    let other = RoomId::derive(&[9; 32], &[9; 16]);

    let got = select(&f.store, &Scope::Room(other)).unwrap();

    assert_eq!(got, Selected::Refused(vec![Refusal::NothingSelected]));
}

#[test]
fn an_author_scope_takes_that_seats_writers_alone() {
    let mut f = fixture();
    take(&mut f, &pin_add("r"));

    let got = selected(&f, &Scope::Author(f.ingest.seat));

    assert_eq!(ranges(&got), [(1, 2), (4, 4)]);
    assert!(got.plans.iter().all(|p| p.erase.writer == f.ingest.writer));
}

#[test]
fn a_room_purge_leaves_quarantines_and_acts_standing_without_their_text() {
    let mut f = fixture();
    let quarantine = quarantine(&f);
    take(&mut f, &quarantine);
    take(&mut f, &pin_add("r"));
    take(
        &mut f,
        &Act::RiskAcceptanceRecord {
            risks: [crate::act::ResidualRisk::R1].into(),
        },
    );
    let before = set_of(&f);
    let room = f.node.personal_room();

    let got = selected(&f, &Scope::Room(room));
    carry_out(&mut f.store, &f.node, &got.plans, None, &mut OsEntropy).unwrap();

    let after = set_of(&f);
    let selectors = |set: &crate::quarantine::QuarantineSet| -> Vec<_> {
        set.active()
            .iter()
            .map(|a| (a.selector.clone(), a.act))
            .collect()
    };
    assert_eq!(selectors(&after), selectors(&before));
    assert_eq!(after.active()[0].reason, "");
    let acts = crate::act::acts(&f.store, &f.node).unwrap();
    assert_eq!(
        crate::act::standing_risk_acceptance(&acts),
        Some([crate::act::ResidualRisk::R1].into())
    );
    assert!(crate::pin::pins(&acts).is_empty());
    let held = f.store.log(f.node.device_writer()).unwrap();
    assert!(
        held.iter()
            .filter(|s| s.link.header.kind == EventKind::PrincipalAct)
            .all(|s| s.content.is_none())
    );
}

/// ADM-07, I5: the content of a tombstone that keeps the structural fields
/// of many acts lies in the payload store (REC-09), and what derives from
/// those acts stands all the same.
#[test]
fn a_room_purge_of_many_acts_leaves_what_derives_from_them_standing() {
    let mut f = fixture();
    let quarantine = quarantine(&f);
    take(&mut f, &quarantine);
    let risks = Act::RiskAcceptanceRecord {
        risks: [crate::act::ResidualRisk::R1].into(),
    };
    take(&mut f, &risks);
    let room = f.node.personal_room();
    for _ in 0..40 {
        take(&mut f, &pin_add(&room.to_string()));
    }
    let got = selected(&f, &Scope::Room(room));

    let done = carry_out(&mut f.store, &f.node, &got.plans, None, &mut OsEntropy).unwrap();

    let in_payload = |at: &Address| f.store.event(*at).unwrap().unwrap().payload.is_some();
    assert!(done.tombstones.iter().any(in_payload));
    let set = set_of(&f);
    let in_force: Vec<&Selector> = set.active().iter().map(|a| &a.selector).collect();
    assert_eq!(in_force, [&Selector::Writer(f.ingest.writer)]);
    let acts = crate::act::acts(&f.store, &f.node).unwrap();
    assert_eq!(
        crate::act::standing_risk_acceptance(&acts),
        Some([crate::act::ResidualRisk::R1].into())
    );
    let tombstones = recorded(&f.store, &[f.node.device_writer()]).unwrap();
    assert_eq!(tombstones.len(), done.tombstones.len());
}

#[test]
fn a_scope_but_room_and_author_still_keeps_principal_acts() {
    let mut f = fixture();
    let act = take(&mut f, &pin_add("r"));

    let got = select(&f.store, &Scope::Writer(act.writer)).unwrap();

    let Selected::Refused(why) = got else {
        panic!("a writer scope took an act");
    };
    assert!(why.contains(&Refusal::Kept {
        address: act,
        kind: EventKind::PrincipalAct
    }));
}

#[test]
fn no_scope_erases_an_arrival_event_and_a_range_holding_one_is_refused() {
    let content = json!({"writer": "w", "first": 1, "last": 2, "headers": "h", "arrived": "peer"});

    keeps(
        EventKind::Arrival,
        content,
        "is an arrival event, which a purge keeps: it says how a range reached this node",
    );
}

/// PRV-01, ADM-06: it names no path and no content to erase.
#[test]
fn no_scope_erases_a_backup_event_and_a_range_holding_one_is_refused() {
    keeps(
        EventKind::Backup,
        json!({"writers": 2, "events": 9}),
        "is a backup event, which a purge keeps: it says only how much a backup held",
    );
}

/// Asserts that no scope over the device seat erases its event of `kind`
/// that holds `content`, and that a range of it is refused, saying `why`.
fn keeps(kind: EventKind, content: serde_json::Value, why: &str) {
    let mut f = fixture();
    let device = f.node.device_writer();
    let event = NewEvent {
        provenance: Provenance::Structural,
        content,
        ..line(9, kind)
    };
    let at = f.store.append(device, &[event]).unwrap()[0];
    take(&mut f, &pin_add("r"));
    let kept = Refusal::Kept { address: at, kind };
    let seat = f.store.seat(device).unwrap().unwrap().seat;

    for scope in [Scope::Room(f.node.personal_room()), Scope::Author(seat)] {
        let got = selected(&f, &scope);

        assert!(got.kept.contains(&kept), "{}", scope.describe());
        assert!(got.plans.iter().all(|p| !p.tombstone.covers(at)));
        carry_out(&mut f.store, &f.node, &got.plans, None, &mut OsEntropy).unwrap();
        take(&mut f, &pin_add("r"));
    }

    assert!(f.store.event(at).unwrap().unwrap().content.is_some());
    let range = plan(&f.store, device, at.seq, at.seq, &Reason::Purged).unwrap();
    assert_eq!(kept.to_string(), format!("{at} {why}"));
    assert_eq!(range, Planned::Refused(vec![kept]));
}

#[test]
fn a_room_and_an_author_scope_are_named_in_words() {
    let f = fixture();
    let room = f.node.personal_room();

    assert_eq!(Scope::Room(room).describe(), format!("room {room}"));
    assert_eq!(
        Scope::Author(f.ingest.seat).describe(),
        format!("author {}", f.ingest.seat)
    );
}

#[test]
fn purged_and_held_acts_are_read_together_in_seq_order() {
    let mut f = fixture();
    let first = take(&mut f, &pin_add("r"));
    let got = selected(&f, &Scope::Room(f.node.personal_room()));
    carry_out(&mut f.store, &f.node, &got.plans, None, &mut OsEntropy).unwrap();
    let second = take(&mut f, &pin_add("r"));
    let device = f.node.device_writer();
    let damaged = NewEvent {
        content: json!({"not": "a tombstone"}),
        ..line(7, EventKind::Tombstone)
    };
    f.store.append(device, &[damaged]).unwrap();

    let acts = kept::acts(&f.store, &[device], device).unwrap();

    let seqs: Vec<Seq> = acts.iter().map(|(seq, _)| *seq).collect();
    assert_eq!(seqs, [first.seq, second.seq]);
    assert_eq!(acts[0].1.get("text"), None);
    assert_eq!(acts[1].1["text"], "keep it small");
}

/// REC-17: a read that a purge overtakes gives none of what it erased.
#[test]
fn an_act_purged_after_it_was_read_gives_only_what_its_tombstone_keeps() {
    let mut f = fixture();
    let device = f.node.device_writer();
    let pin = take(&mut f, &pin_add("r"));
    let held = f.store.contents(device, EventKind::PrincipalAct).unwrap();
    assert_eq!(held.last().unwrap().1["text"], "keep it small");
    let got = selected(&f, &Scope::Room(f.node.personal_room()));
    carry_out(&mut f.store, &f.node, &got.plans, None, &mut OsEntropy).unwrap();

    let acts = kept::with_purged(&f.store, &[device], device, held).unwrap();

    let (seq, content) = acts.last().unwrap();
    assert_eq!((*seq, content.get("text")), (pin.seq, None));
    assert_eq!(content["act"], "pin_add");
}

#[test]
fn a_scope_takes_a_range_only_where_it_would_erase_something_of_it() {
    let mut f = fixture();
    let device = f.node.device_writer();
    let text = take(&mut f, &pin_add("r")).seq.get();
    let structure = take(&mut f, &Act::CaptureOff).seq.get();
    let room = Scope::Room(f.node.personal_room());
    let takes = |scope: &Scope, writer, first, last| {
        let range = Reinstate {
            writer,
            first: seq(first),
            last: seq(last),
        };
        takes(&f.store, scope, &[range]).unwrap()
    };

    let ingest = f.ingest.writer;
    assert!(takes(&room, ingest, 1, 4) && takes(&room, ingest, 4, 4));
    assert!(!takes(&room, ingest, 3, 3), "of a kind a purge keeps");
    assert!(takes(&room, device, text, text), "a pin's text");
    let kept = "an act of structural fields alone, all of them kept";
    assert!(!takes(&room, device, structure, structure), "{kept}");
    let web = Scope::Provenance(Provenance::Web);
    assert!(takes(&web, ingest, 1, 1) && !takes(&web, device, 1, structure));
    let elsewhere = Scope::Writer(device);
    assert!(!takes(&elsewhere, ingest, 1, 4), "another writer");
    let got = selected(&f, &Scope::Writer(ingest));
    carry_out(&mut f.store, &f.node, &got.plans, None, &mut OsEntropy).unwrap();
    let all = Reinstate {
        writer: ingest,
        first: seq(1),
        last: seq(4),
    };
    assert!(
        !super::takes(&f.store, &room, &[all]).unwrap(),
        "erased already"
    );
}

mod capture_state;
mod created_rooms;
