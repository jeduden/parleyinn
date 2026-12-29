use super::*;
use crate::home::Home;
use crate::node_identity::IdentitySource;
use crate::purge::prompts::tests::{prompted, recorded_by, undated};
use crate::tests::Draws;
use key::random::OsEntropy;
use testkit::{TempDir, transcript};

const T0: u64 = 1_760_000_000;

fn seq(n: u64) -> Seq {
    Seq::new(n).unwrap()
}

struct Fixture {
    _dir: TempDir,
    store: Store,
    node: Node,
    ingest: store::StoredSeat,
}

fn line(n: u8, class: Provenance, kind: EventKind) -> NewEvent {
    NewEvent {
        kind,
        provenance: class,
        content: json!({"text": format!("line {n}")}),
        commitment_key: CommitmentKey::from_bytes([n; 32]),
        transcript_timestamp: None,
    }
}

/// The home in `dir`, of the identity the fixture wrote there.
fn home_in(dir: &TempDir) -> Home {
    let root = dir.path().join(".parinn");

    Home::locate(Some(root.as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![dir.path().join("machine-id")]))
}

/// A node with an ingest seat; no event yet.
fn fixture() -> Fixture {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("machine-id"), "first").unwrap();
    let home = home_in(&dir);
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let ingest = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();

    Fixture {
        _dir: dir,
        store,
        node,
        ingest,
    }
}

impl Fixture {
    fn lines(&mut self, classes: &[Provenance]) {
        let events: Vec<NewEvent> = classes
            .iter()
            .zip(1..)
            .map(|(c, n)| line(n, c.clone(), EventKind::TranscriptLine))
            .collect();
        self.store.append(self.ingest.writer, &events).unwrap();
    }

    fn mark(&mut self, now: u64) -> Option<Address> {
        mark(&mut self.store, &self.node, now, &mut OsEntropy).unwrap()
    }

    /// The writer of one more ingest seat.
    fn another_seat(&mut self) -> WriterId {
        let home = home_in(&self._dir);
        let seat = self
            .node
            .certify_ingest_seat(&home, &mut self.store, &mut OsEntropy);

        seat.unwrap().writer
    }

    /// Has the ingest seat's writer record a run whose transcript has
    /// bytes past the ingest marker, so a purge refuses it (ADM-07).
    fn pend_ingest(&mut self) {
        self.store
            .add_run(&store::IngestedRun {
                writer: self.ingest.writer,
                path: "/t/a.jsonl".to_owned(),
                harness_session: "s".to_owned(),
                agent_id: None,
            })
            .unwrap();
        let source = self.store.start_generation("/t/a.jsonl", "/t").unwrap();
        let mut position = store::Position::start();
        position.seen = 10;
        self.store.advance(source.id, &position).unwrap();
    }

    /// What applying `policies` at `now` did, which must not fail.
    fn applied(&mut self, policies: &[Policy], now: u64) -> Applied {
        let mut applied = Applied::default();
        let (store, node) = (&mut self.store, &self.node);
        apply(
            store,
            node,
            policies,
            now,
            &mut OsEntropy,
            &owes,
            &mut applied,
        )
        .unwrap();

        applied
    }

    fn aged(&self, policies: &[Policy], now: u64) -> Vec<(u64, u64, String)> {
        aged(&self.store, self.node.personal_room(), policies, now)
            .unwrap()
            .into_iter()
            .filter(|a| a.writer == self.ingest.writer)
            .map(|a| (a.first.get(), a.last.get(), a.policy))
            .collect()
    }
}

fn policy(class: Provenance, days: u64) -> Policy {
    Policy {
        key: format!("retention_policy.*.{}", class.name()),
        room: None,
        class,
        days,
    }
}

/// The seqs of each range `done` purged, first and last.
fn ranges(done: &Done) -> Vec<(u64, u64)> {
    done.plans
        .iter()
        .map(|p| (p.erase.first.get(), p.erase.last.get()))
        .collect()
}

/// The one entry a purge of `plans` under the policies `behind` owes in
/// these tests.
fn owes(plans: &[Plan], _: Beside, behind: &[String]) -> Vec<Owing> {
    vec![Owing {
        operation: "purge".to_owned(),
        detail: format!("{} ranges", plans.len()),
        range: None,
        count: None,
        selected: None,
        copy: false,
        policies: behind.to_vec(),
    }]
}

/// The number of each purge that owes an entry, what it says and the
/// policies it names.
fn owed(store: &Store) -> Vec<(u64, String, Vec<String>)> {
    let owed = store.owed().unwrap().into_iter();

    owed.map(|o| match o.by {
        store::OwedBy::Purge(number) => (number, o.entry.detail, o.entry.policies),
        by => panic!("{by:?} is no purge"),
    })
    .collect()
}

/// Whether applying the policies purged, refused and found nothing.
fn did_nothing(applied: &Applied) -> bool {
    let Applied {
        purged,
        refused,
        undated,
    } = applied;

    purged.is_none() && refused.is_empty() && *undated == 0
}

#[test]
fn a_mark_is_recorded_when_none_is_or_the_last_is_an_interval_old() {
    let mut f = fixture();

    let first = f.mark(T0).unwrap();
    assert_eq!(first.writer, f.node.device_writer());
    assert_eq!(f.mark(T0 + MARK_EVERY - 1), None);
    assert!(f.mark(T0 + MARK_EVERY).is_some());
    assert_eq!(f.mark(T0 + 5), None, "a clock gone back records none");

    let log = f.store.log(f.node.device_writer()).unwrap();
    let marks: Vec<&store::Stored> = log
        .iter()
        .filter(|s| s.link.header.kind == EventKind::TimeMark)
        .collect();
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[0].link.header.provenance, Provenance::Structural);
    assert_eq!(marks[1].content, Some(json!({"time": T0 + MARK_EVERY})));
}

#[test]
fn an_event_ages_from_the_first_mark_after_it_not_from_when_it_was_recorded() {
    let mut f = fixture();
    f.lines(&[Provenance::Web, Provenance::Web]);
    let policies = [policy(Provenance::Web, 30)];
    // No mark follows the events yet: they have no age.
    assert!(f.aged(&policies, T0 + 90 * DAY).is_empty());
    f.mark(T0);
    f.store
        .append(
            f.ingest.writer,
            &[line(3, Provenance::Web, EventKind::TranscriptLine)],
        )
        .unwrap();

    assert!(
        f.aged(&policies, T0 + 30 * DAY).is_empty(),
        "not past the window"
    );
    assert_eq!(
        f.aged(&policies, T0 + 30 * DAY + 1),
        [(1, 2, "retention_policy.*.web".to_owned())],
        "the third follows no mark yet"
    );
    f.mark(T0 + 40 * DAY);
    assert_eq!(f.aged(&policies, T0 + 40 * DAY).len(), 1);
    assert_eq!(f.aged(&policies, T0 + 70 * DAY + 1)[0].1, 3);
}

#[test]
fn only_a_covered_class_ages_and_a_run_ends_where_the_class_changes() {
    let mut f = fixture();
    f.lines(&[
        Provenance::Web,
        Provenance::Web,
        Provenance::User,
        Provenance::Web,
        Provenance::File,
    ]);
    f.mark(T0);
    let policies = [policy(Provenance::Web, 1), policy(Provenance::File, 1)];

    let aged = f.aged(&policies, T0 + 2 * DAY);

    let ranges: Vec<(u64, u64)> = aged.iter().map(|(a, b, _)| (*a, *b)).collect();
    assert_eq!(ranges, [(1, 2), (4, 4), (5, 5)]);
    assert!(
        f.aged(&[], T0 + 2 * DAY).is_empty(),
        "the default keeps everything"
    );
}

#[test]
fn a_room_s_own_policy_wins_over_the_one_for_every_room_and_another_room_has_none() {
    let mut f = fixture();
    f.lines(&[Provenance::Web]);
    f.mark(T0);
    let room = f.ingest.room;
    let other = RoomId::derive(&[9; 32], &[9; 16]);
    let every = policy(Provenance::Web, 1);
    let own = Policy {
        key: "own".to_owned(),
        room: Some(room),
        days: 100,
        ..policy(Provenance::Web, 1)
    };
    let elsewhere = Policy {
        key: "elsewhere".to_owned(),
        room: Some(other),
        days: 1,
        ..policy(Provenance::Web, 1)
    };
    let now = T0 + 2 * DAY;

    assert_eq!(f.aged(&[every.clone(), own.clone()], now), []);
    assert_eq!(f.aged(&[every, own], T0 + 101 * DAY)[0].2, "own");
    assert_eq!(
        f.aged(&[elsewhere], now),
        [],
        "a policy of another room covers none"
    );
}

#[test]
fn a_purge_may_not_erase_what_it_keeps_nor_an_erased_event_again() {
    let mut f = fixture();
    f.store
        .append(
            f.ingest.writer,
            &[
                line(1, Provenance::Web, EventKind::TranscriptLine),
                line(2, Provenance::Web, EventKind::RepeatReference),
                line(3, Provenance::Web, EventKind::UnparsedLine),
            ],
        )
        .unwrap();
    f.mark(T0);
    let policies = [policy(Provenance::Web, 1)];
    let now = T0 + 2 * DAY;
    assert_eq!(
        f.aged(&policies, now).len(),
        2,
        "the reference ends the run"
    );

    let planned = crate::purge::plan(
        &f.store,
        f.ingest.writer,
        seq(3),
        seq(3),
        &crate::purge::Reason::Purged,
    )
    .unwrap();
    let crate::purge::Planned::Ready(plan) = planned else {
        panic!("refused");
    };
    crate::purge::carry_out(
        &mut f.store,
        &f.node,
        std::slice::from_ref(&plan),
        None,
        &[],
        &mut OsEntropy,
    )
    .unwrap();

    assert_eq!(
        f.aged(&policies, now).len(),
        1,
        "an erased event ages no more"
    );
}

#[test]
fn the_device_seat_s_own_events_age_from_the_mark_after_them() {
    let mut f = fixture();
    let device = f.node.device_writer();
    f.store
        .append(device, &[line(1, Provenance::Assistant, EventKind::Recall)])
        .unwrap();
    f.mark(T0);
    let policies = [policy(Provenance::Assistant, 1)];

    let found = aged(&f.store, f.node.personal_room(), &policies, T0 + 2 * DAY).unwrap();

    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].writer, found[0].first),
        (
            device,
            seq(f.store.head(device).unwrap().unwrap().get() - 1)
        )
    );
}

#[test]
fn a_citation_no_mark_follows_dates_nothing() {
    let mut f = fixture();
    f.lines(&[Provenance::Web]);
    f.store
        .append(
            f.node.device_writer(),
            &[line(9, Provenance::Structural, EventKind::Recall)],
        )
        .unwrap();

    assert!(
        f.aged(&[policy(Provenance::Web, 1)], T0 + 9 * DAY)
            .is_empty()
    );
}

#[test]
fn applying_marks_the_time_then_purges_what_a_window_has_passed_naming_the_policy() {
    let mut f = fixture();
    f.lines(&[Provenance::Web, Provenance::User]);
    let policies = [policy(Provenance::Web, 30)];

    let first = f.applied(&policies, T0);
    assert!(
        did_nothing(&first),
        "the mark dates the events; nothing is old yet"
    );
    let later = f.applied(&policies, T0 + 31 * DAY);

    let done = later.purged.unwrap();
    assert_eq!(ranges(&done), [(1, 1)]);
    assert_eq!(done.act, None);
    let tombstone = f.store.event(done.tombstones[0]).unwrap().unwrap();
    let tombstone = crate::purge::Tombstone::from_value(&tombstone.content.unwrap()).unwrap();
    assert_eq!(tombstone.reason, "retention");
    assert_eq!(tombstone.policy.as_deref(), Some("retention_policy.*.web"));
    let log = f.store.log(f.ingest.writer).unwrap();
    assert!(
        log[0].content.is_none() && log[1].content.is_some(),
        "a user line is kept"
    );
    assert!(crate::verify::verify(&f.store, &f.node.device().public()).is_ok());
}

#[test]
fn with_no_policy_applying_records_no_mark_and_removes_nothing() {
    let mut f = fixture();
    f.lines(&[Provenance::Web]);
    let before = f.store.head(f.node.device_writer()).unwrap();

    let applied = f.applied(&[], T0 + 900 * DAY);

    assert!(did_nothing(&applied));
    assert_eq!(f.store.head(f.node.device_writer()).unwrap(), before);
    assert!(f.store.log(f.ingest.writer).unwrap()[0].content.is_some());
}

#[test]
fn a_range_a_purge_refuses_is_reported_not_purged() {
    let mut f = fixture();
    f.lines(&[Provenance::Web]);
    f.pend_ingest();
    let policies = [policy(Provenance::Web, 1)];
    f.applied(&policies, T0);

    let applied = f.applied(&policies, T0 + 3 * DAY);

    assert!(applied.purged.is_none());
    assert_eq!(
        applied.refused[0].1,
        [Refusal::PendingIngest {
            writer: f.ingest.writer
        }]
    );
    assert!(f.store.log(f.ingest.writer).unwrap()[0].content.is_some());
}

#[test]
fn a_failure_to_draw_a_key_stops_the_application() {
    let mut f = fixture();
    let policies = [policy(Provenance::Web, 1)];
    let mut applied = Applied::default();

    let e = apply(
        &mut f.store,
        &f.node,
        &policies,
        T0,
        &mut Draws(0),
        &owes,
        &mut applied,
    );

    assert!(e.is_err());
    assert!(did_nothing(&applied));
}

/// REC-15, ADM-07: whatever aged out goes in one purge, so a failure before it
/// leaves every range whole for the next ingest, none erased and not
/// reported.
#[test]
fn a_key_that_cannot_be_drawn_for_one_range_leaves_every_range_whole() {
    let mut f = fixture();
    f.lines(&[Provenance::Web, Provenance::User, Provenance::Web]);
    let policies = [policy(Provenance::Web, 30)];
    f.applied(&policies, T0);
    let mut applied = Applied::default();

    // Enough for the time mark and the first range's tombstone, then,
    // as the mark stands, for a tombstone of each range.
    let pass = |f: &mut Fixture, applied: &mut Applied| {
        let (store, now) = (&mut f.store, T0 + 31 * DAY);
        let keys = &mut Draws(2);
        apply(store, &f.node, &policies, now, keys, &owes, applied).is_ok()
    };

    assert!(!pass(&mut f, &mut applied));

    assert!(did_nothing(&applied));
    let log = f.store.log(f.ingest.writer).unwrap();
    assert!(log.iter().all(|e| e.content.is_some()));
    assert!(pass(&mut f, &mut applied));
    assert_eq!(ranges(&applied.purged.unwrap()), [(1, 1), (3, 3)]);
}

/// ADM-07, I6: a range refused before the failure stays refused, so its
/// caller still audits it.
#[test]
fn a_range_refused_before_a_key_cannot_be_drawn_is_still_reported() {
    let mut f = fixture();
    f.lines(&[Provenance::Web]);
    let other = f.another_seat();
    let aged = line(9, Provenance::Web, EventKind::TranscriptLine);
    f.store.append(other, &[aged]).unwrap();
    f.pend_ingest();
    let policies = [policy(Provenance::Web, 1)];
    f.applied(&policies, T0);
    let mut applied = Applied::default();

    // Enough for the time mark alone.
    let e = apply(
        &mut f.store,
        &f.node,
        &policies,
        T0 + 3 * DAY,
        &mut Draws(1),
        &owes,
        &mut applied,
    );

    assert!(e.is_err());
    assert!(applied.purged.is_none());
    let refused: Vec<WriterId> = applied.refused.iter().map(|(a, _)| a.writer).collect();
    assert_eq!(refused, [f.ingest.writer]);
}

/// REC-15, SEC-31: whatever aged out goes in one purge, each range under
/// its own policy, with every copy of it however young.
#[test]
fn applying_purges_all_that_aged_out_at_once_and_the_copies_of_it() {
    let mut f = fixture();
    let writer = f.ingest.writer;
    let first = Address::new(writer, seq(1)).full(&f.node.personal_room());
    let text = transcript::envelope(&json!([{"address": first}]));
    let pair = transcript::mcp_pair("mcp__parinn__event_get", 1, &text).unwrap();
    let copy = NewEvent {
        content: json!({"text": pair[1].to_string()}),
        ..line(
            4,
            Provenance::Mcp("parinn".to_owned()),
            EventKind::TranscriptLine,
        )
    };
    f.lines(&[Provenance::Web, Provenance::User, Provenance::HarnessText]);
    f.store.append(writer, &[copy]).unwrap();
    f.mark(T0);
    let policies = [
        policy(Provenance::Web, 1),
        policy(Provenance::HarnessText, 2),
    ];

    let applied = f.applied(&policies, T0 + 3 * DAY);

    let done = applied.purged.unwrap();
    assert_eq!(ranges(&done), [(1, 1), (3, 3), (4, 4)]);
    assert_eq!((done.erased, done.copies), (3, 1));
    let named = done.plans.iter().map(|p| p.tombstone.policy.as_deref());
    let [web, text] = [&policies[0].key, &policies[1].key].map(|k| Some(k.as_str()));
    let expected = [web, text, web];
    assert!(named.eq(expected), "a copy goes for its original's policy");
}

#[test]
fn a_user_policy_takes_the_prompt_commitments_older_than_its_window_in_its_room() {
    let mut f = fixture();
    let (here, other) = (f.node.personal_room(), RoomId::derive(&[8; 32], &[8; 16]));
    recorded_by(&mut f.store, f.ingest.writer, "here", None);
    let unseated = WriterId::derive(&[7; 32]);
    recorded_by(&mut f.store, unseated, "unseated", None);
    for (session, id, at) in [
        ("here", "old", T0),
        ("here", "young", T0 + 2 * DAY),
        ("nowhere", "unknown", T0),
        ("unseated", "roomless", T0),
    ] {
        prompted(&mut f.store, session, id, at);
    }
    undated(&mut f.store, "here", "undated");
    let device = f.node.device_writer();
    for at in [T0, T0 + 2 * DAY] {
        mark(&mut f.store, &f.node, at, &mut OsEntropy).unwrap();
    }
    let undated = |policies: &[Policy]| {
        let found = aged_prompt_commitments(&f.store, &[device], policies, T0 + 3 * DAY);
        found.unwrap().1
    };
    let ids = |policies: &[Policy]| -> Vec<String> {
        let found = aged_prompt_commitments(&f.store, &[device], policies, T0 + 3 * DAY);
        let (aged, _) = found.unwrap();
        aged.into_iter().map(|((_, id), _)| id).collect()
    };
    let of = |room, class, days| Policy {
        room: Some(room),
        ..policy(class, days)
    };

    let every = ids(&[policy(Provenance::User, 1)]);
    assert_eq!(every, ["old", "unknown", "roomless"], "none without a time");
    assert_eq!(ids(&[of(here, Provenance::User, 1)]), ["old"]);
    let none: [&str; 0] = [];
    assert_eq!(ids(&[of(other, Provenance::User, 1)]), none);
    assert_eq!(ids(&[policy(Provenance::Web, 1)]), none);
    assert_eq!(undated(&[policy(Provenance::User, 1)]), 1);
    assert_eq!(undated(&[policy(Provenance::Web, 1)]), 0, "covers none");
    let both = [policy(Provenance::User, 1), of(here, Provenance::User, 9)];
    let roomless = ["unknown", "roomless"];
    assert_eq!(
        ids(&both),
        roomless,
        "the room's own policy covers the rest"
    );
}

/// REC-15: a prompt commitment ages from the first time mark not earlier
/// than its hook, and not at all before there is one.
#[test]
fn a_prompt_commitment_ages_from_the_first_time_mark_after_it() {
    let mut f = fixture();
    prompted(&mut f.store, "nowhere", "typed", T0);
    let (device, policies) = (f.node.device_writer(), [policy(Provenance::User, 1)]);
    mark(&mut f.store, &f.node, T0 - DAY, &mut OsEntropy).unwrap();
    let aged = |store: &Store, now| {
        let found = aged_prompt_commitments(store, &[device], &policies, now);
        found.unwrap().0.len()
    };

    assert_eq!(aged(&f.store, T0 + 9 * DAY), 0, "no mark after it");
    mark(&mut f.store, &f.node, T0 + 2 * DAY, &mut OsEntropy).unwrap();

    assert_eq!(aged(&f.store, T0 + 3 * DAY), 0, "a day after its mark");
    assert_eq!(aged(&f.store, T0 + 3 * DAY + 1), 1);
}

/// REC-15: the mark a prompt commitment ages from may be of its hook's
/// own second, and of any device.
#[test]
fn a_prompt_commitment_ages_from_a_mark_of_its_own_second_on_any_device() {
    let mut f = fixture();
    prompted(&mut f.store, "nowhere", "typed", T0);
    let (device, policies) = (f.node.device_writer(), [policy(Provenance::User, 1)]);
    let elsewhere = WriterId::derive(&[9; 32]);
    mark(&mut f.store, &f.node, T0, &mut OsEntropy).unwrap();

    let aged = |devices: &[WriterId]| {
        let found = aged_prompt_commitments(&f.store, devices, &policies, T0 + DAY + 1);
        found.unwrap().0.len()
    };

    assert_eq!(aged(&[elsewhere]), 0, "no mark of that device");
    assert_eq!(aged(&[elsewhere, device]), 1);
}

/// REC-15, SEC-31: a prompt commitment ages like the prompt it commits to, also
/// when no line was ever matched to it and nothing else has aged out.
#[test]
fn applying_erases_an_aged_prompt_commitment_though_no_event_has_aged_out() {
    let mut f = fixture();
    prompted(&mut f.store, "nowhere", "unmatched", T0);
    let policies = [policy(Provenance::User, 1), policy(Provenance::Web, 1)];

    let early = f.applied(&policies, T0 + DAY);
    assert!(early.purged.is_none(), "not older than its window");
    let applied = f.applied(&policies, T0 + 3 * DAY);

    let done = applied.purged.unwrap();
    assert_eq!(
        (done.plans.len(), done.erased, done.prompt_commitments),
        (0, 0, 1)
    );
    assert_eq!(
        owed(&f.store),
        [(1, "0 ranges".to_owned(), vec![policies[0].key.clone()])]
    );
    let again = f.applied(&policies, T0 + 4 * DAY);
    assert!(again.purged.is_none(), "nothing is left to erase");
}
