use super::super::tests::{Fixture, fixture, line, ready, seq};
use super::*;
use crate::purge::{TRIES, Tombstone, carry_out};
use key::random::OsEntropy;
use record::event::Provenance;
use record::id::{RoomId, WriterId};
use serde_json::json;
use store::NewEvent;

/// A line of `kind` holding a recall result whose items name
/// `addresses`.
fn result_line(n: u8, kind: EventKind, addresses: &[Address]) -> NewEvent {
    let room = RoomId::derive(&[1; 32], &[1; 16]);
    let items: Vec<_> = addresses
        .iter()
        .map(|a| json!({"address": a.full(&room)}))
        .collect();
    let result = json!({(recall_result::ENVELOPE_KEY): 1, "items": items}).to_string();

    NewEvent {
        content: json!({"line": n, "text": json!({"content": result}).to_string()}),
        ..line(n, kind)
    }
}

/// [`result_line`] of a transcript line.
fn result(n: u8, addresses: &[Address]) -> NewEvent {
    result_line(n, EventKind::TranscriptLine, addresses)
}

impl Fixture {
    fn at(&self, n: u64) -> Address {
        Address::new(self.ingest.writer, seq(n))
    }

    /// Appends `events` to the ingest seat, whose log holds four.
    fn append(&mut self, events: &[NewEvent]) {
        self.store.append(self.ingest.writer, events).unwrap();
    }

    /// The copies the purge of `plans` leaves behind.
    fn copies(&self, plans: &[Plan]) -> Vec<Plan> {
        let mut results = RecallResults::new();
        results.read_on(&self.store).unwrap();
        results.naming(&self.store, plans).unwrap()
    }
}

/// The seqs each plan purges, first and last.
fn ranges(plans: &[Plan]) -> Vec<(u64, u64)> {
    plans
        .iter()
        .map(|p| (p.erase.first.get(), p.erase.last.get()))
        .collect()
}

#[test]
fn each_line_naming_a_purged_event_is_a_copy_and_so_is_each_naming_that_line() {
    let mut f = fixture();
    // Read before the line it names, as a line of an earlier writer is.
    let ahead = f.at(9);
    f.append(&[
        result(5, &[ahead]),
        result_line(6, EventKind::UnparsedLine, &[f.at(4), f.at(1)]),
        line(7, EventKind::TranscriptLine),
        result(8, &[f.at(7), f.at(2)]),
        result(9, &[f.at(6)]),
    ]);
    let plan = ready(f.plan(1, 1));

    let copies = f.copies(std::slice::from_ref(&plan));

    assert_eq!(ranges(&copies), [(5, 6), (9, 9)]);
    assert!(copies.iter().all(|c| c.copy) && !plan.copy);
    assert_eq!(copies[0].held, 2);
    assert_eq!(copies[0].tombstone.reason, "purged");
}

/// What a person typed, and what the model wrote or called a tool with,
/// is their own text even where it quotes a recall result (I1).
#[test]
fn a_line_that_can_be_no_tool_s_result_is_no_copy_though_it_quotes_one() {
    let mut f = fixture();
    let of = |n, provenance| NewEvent {
        provenance,
        ..result(n, &[f.at(1)])
    };
    let lines = [
        of(5, Provenance::User),
        of(6, Provenance::Assistant),
        of(7, Provenance::ToolCall),
        of(8, Provenance::HarnessText),
        of(9, Provenance::Mcp("parinn".to_owned())),
    ];
    f.append(&lines);
    let plan = ready(f.plan(1, 1));

    assert_eq!(ranges(&f.copies(std::slice::from_ref(&plan))), [(8, 9)]);
}

#[test]
fn a_copy_in_another_writer_goes_in_a_range_of_its_own() {
    let mut f = fixture();
    let other = WriterId::derive(&[9; 32]);
    let copies = |f: &Fixture| [result(5, &[f.at(1)]), result(6, &[f.at(1)])];
    f.append(&copies(&f));
    let events = copies(&f);
    f.store.append(other, &events).unwrap();
    let plan = ready(f.plan(1, 1));

    let mut found: Vec<_> = f
        .copies(std::slice::from_ref(&plan))
        .iter()
        .map(|p| (p.erase.writer, p.erase.first.get(), p.erase.last.get()))
        .collect();
    found.sort_unstable();

    let mut want = [(f.ingest.writer, 5, 6), (other, 1, 2)];
    want.sort_unstable();
    assert_eq!(found, want);
}

/// A pending ingest marker keeps a person from purging a run half read.
/// It does not keep a copy already recorded there (SEC-31): what the
/// ingest reads later is refused as it comes.
#[test]
fn a_copy_goes_though_its_run_has_a_pending_ingest_marker() {
    let mut f = fixture();
    let other = WriterId::derive(&[9; 32]);
    let copy = result(5, &[f.at(1)]);
    f.store.append(other, &[copy]).unwrap();
    f.store
        .add_run(&store::IngestedRun {
            writer: other,
            path: "/t/b.jsonl".to_owned(),
            harness_session: "b".to_owned(),
            agent_id: None,
        })
        .unwrap();
    let source = f.store.start_generation("/t/b.jsonl", "/t").unwrap();
    let mut position = store::Position::start();
    position.seen = 10;
    f.store.advance(source.id, &position).unwrap();
    assert!(crate::purge::pending_ingest(&f.store, other).unwrap());
    let plan = ready(f.plan(1, 1));

    let copies = f.copies(std::slice::from_ref(&plan));

    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].erase.writer, other);
}

#[test]
fn a_range_holds_the_consecutive_lines_of_one_writer_that_go_for_one_reason() {
    let mut writers = [1, 2].map(|n| WriterId::derive(&[n; 32]));
    writers.sort_unstable();
    let [a, b] = writers;
    let retention = Reason::Retention {
        policy: "p".to_owned(),
    };
    let lines = [
        (a, 1, Reason::Purged),
        (a, 2, Reason::Purged),
        (a, 3, retention.clone()),
        (a, 5, retention.clone()),
        // The seq after `a`'s last, in another writer.
        (b, 6, retention.clone()),
    ]
    .map(|(writer, n, reason)| (Address::new(writer, seq(n)), reason));

    let ranges = contiguous(BTreeMap::from(lines));

    let at = |writer, n| Address::new(writer, seq(n));
    let want = [
        (at(a, 1), seq(2), Reason::Purged),
        (at(a, 3), seq(3), retention.clone()),
        (at(a, 5), seq(5), retention.clone()),
        (at(b, 6), seq(6), retention),
    ];
    assert_eq!(ranges, want);
}

#[test]
fn a_line_the_purge_takes_already_is_no_copy_of_its_own() {
    let mut f = fixture();
    f.append(&[result(5, &[f.at(4)])]);
    let plan = ready(f.plan(4, 5));

    assert_eq!(f.copies(std::slice::from_ref(&plan)), []);
}

#[test]
fn a_copy_goes_for_the_reason_the_event_it_names_does() {
    let mut f = fixture();
    let of = |policy: &str| Reason::Retention {
        policy: policy.to_owned(),
    };
    let (first, second) = (f.at(1), f.at(2));
    f.append(&[result(5, &[first]), result(6, &[second])]);
    let writer = f.ingest.writer;
    let plan = |n, reason| {
        let planned = crate::purge::plan(&f.store, writer, seq(n), seq(n), reason);
        ready(planned.unwrap())
    };

    let copies = f.copies(&[plan(1, &of("a")), plan(2, &of("b"))]);

    assert_eq!(ranges(&copies), [(5, 5), (6, 6)], "one range each");
    let policies: Vec<_> = copies.iter().map(|p| p.tombstone.policy.clone()).collect();
    assert_eq!(policies, [Some("a".to_owned()), Some("b".to_owned())]);
}

#[test]
fn carrying_a_purge_out_takes_its_copies_with_a_tombstone_for_each_range() {
    let mut f = fixture();
    f.append(&[result(5, &[f.at(1)]), line(6, EventKind::TranscriptLine)]);
    let plan = ready(f.plan(1, 1));

    let done = carry_out(&mut f.store, &f.node, &[plan], None, &[], &mut OsEntropy).unwrap();

    assert_eq!((done.erased, done.copies, done.unread), (2, 1, 0));
    assert_eq!(ranges(&done.plans), [(1, 1), (5, 5)]);
    let recorded: Vec<Tombstone> = done
        .tombstones
        .iter()
        .filter_map(|a| f.store.event(*a).unwrap()?.content)
        .filter_map(|c| Tombstone::from_value(&c))
        .collect();
    let planned: Vec<Tombstone> = done.plans.iter().map(|p| p.tombstone.clone()).collect();
    assert_eq!(recorded, planned);
    let held: Vec<bool> = f
        .store
        .log(f.ingest.writer)
        .unwrap()
        .iter()
        .map(|s| s.content.is_some())
        .collect();
    assert_eq!(held, [false, true, true, true, false, true]);
}

/// I6: a line is read once for a recall result and, in the purged range,
/// again for its `prompt_id`. A damaged one is still one event.
#[test]
fn a_damaged_line_in_the_purged_range_is_counted_unread_once() {
    let mut f = fixture();
    let long = |n| NewEvent {
        content: json!({"text": "x".repeat(9_000)}),
        ..line(n, EventKind::TranscriptLine)
    };
    f.append(&[long(5), long(6)]);
    std::fs::remove_dir_all(f.payloads()).unwrap();
    let plan = ready(f.plan(5, 5));

    let done = carry_out(&mut f.store, &f.node, &[plan], None, &[], &mut OsEntropy).unwrap();

    assert_eq!((done.erased, done.unread), (1, 2), "that one and seq 6");
}

/// Entropy that has another command record an event each time a purge
/// draws a key, so its plan is overtaken `times` times.
struct Racing {
    other: Store,
    writer: record::id::WriterId,
    event: NewEvent,
    times: usize,
}

impl key::random::Entropy for Racing {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), key::KeyError> {
        if self.times > 0 {
            self.times -= 1;
            let event = std::slice::from_ref(&self.event);
            self.other.append(self.writer, event).unwrap();
        }
        OsEntropy.fill(bytes)
    }
}

impl Racing {
    /// Another command recording `event` in `f`'s ingest seat.
    fn against(f: &Fixture, event: NewEvent, times: usize) -> Self {
        Self {
            other: f.reopened(),
            writer: f.ingest.writer,
            event,
            times,
        }
    }
}

#[test]
fn a_copy_recorded_while_the_purge_is_planned_goes_with_it() {
    let mut f = fixture();
    let plan = ready(f.plan(1, 1));
    let mut racing = Racing::against(&f, result(5, &[f.at(1)]), 1);

    let done = carry_out(&mut f.store, &f.node, &[plan], None, &[], &mut racing).unwrap();

    assert_eq!(done.copies, 1);
    assert_eq!(ranges(&done.plans), [(1, 1), (5, 5)]);
}

#[test]
fn a_purge_overtaken_every_time_gives_up_having_changed_nothing() {
    let mut f = fixture();
    let plan = ready(f.plan(1, 1));
    let mut racing = Racing::against(&f, result(5, &[f.at(2)]), usize::MAX);
    let before = f.store.head(f.node.device_writer()).unwrap();

    let refused = carry_out(&mut f.store, &f.node, &[plan], None, &[], &mut racing).unwrap_err();

    assert!(refused.to_string().contains("another command"), "{refused}");
    assert_eq!(usize::MAX - racing.times, TRIES);
    assert_eq!(f.store.head(f.node.device_writer()).unwrap(), before);
    assert!(f.store.log(f.ingest.writer).unwrap()[0].content.is_some());
}
