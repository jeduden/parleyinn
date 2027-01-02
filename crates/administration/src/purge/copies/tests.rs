use super::super::tests::{Fixture, fixture, line, ready, seq};
use super::*;
use crate::act::{Act, event};
use crate::purge::{Behind, TRIES, Tombstone, carry_out};
use key::random::OsEntropy;
use record::event::Provenance;
use record::id::{RoomId, WriterId};
use serde_json::json;
use std::mem::MaybeUninit;
use store::NewEvent;
use testkit::transcript;

mod recorded_again;

/// An envelope whose items name `addresses`.
fn envelope(addresses: &[Address]) -> String {
    let room = RoomId::derive(&[1; 32], &[1; 16]);
    let items = addresses
        .iter()
        .map(|a| json!({"address": a.full(&room)}))
        .collect();

    transcript::envelope(&items)
}

/// The line the harness writes of a tool result `text`, recorded under
/// `class`.
fn holding(n: u8, class: Provenance, text: &str) -> NewEvent {
    let pair = transcript::mcp_pair("mcp__parinn__event_get", n.into(), text).unwrap();
    NewEvent {
        content: json!({"line": n, "text": pair[1].to_string()}),
        provenance: class,
        ..line(n, EventKind::TranscriptLine)
    }
}

/// The class of what ParleyInn's own MCP server returned.
fn own() -> Provenance {
    Provenance::Mcp("parinn".to_owned())
}

/// The line of a recall result whose items name `addresses`.
fn result(n: u8, addresses: &[Address]) -> NewEvent {
    holding(n, own(), &envelope(addresses))
}

impl Fixture {
    fn at(&self, n: u64) -> Address {
        Address::new(self.ingest.writer, seq(n))
    }

    /// Appends `events` to the ingest seat, whose log holds four.
    fn append(&mut self, events: &[NewEvent]) {
        self.store.append(self.ingest.writer, events).unwrap();
    }

    /// What the purge of `plans` leaves behind that names what it erases.
    fn left(&self, plans: &[Plan]) -> Copies {
        let mut naming = EnvelopeLines::new();
        naming.read_on(&self.store).unwrap();
        naming.copies(&self.store, plans).unwrap()
    }

    /// The copies among it.
    fn copies(&self, plans: &[Plan]) -> Vec<Plan> {
        self.left(plans).plans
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
fn each_recall_result_of_a_purged_event_is_a_copy_and_so_is_each_of_that_line() {
    let mut f = fixture();
    // Read before the line it names, as a line of an earlier writer is.
    let ahead = f.at(9);
    f.append(&[
        result(5, &[ahead]),
        result(6, &[f.at(4), f.at(1)]),
        line(7, EventKind::TranscriptLine),
        result(8, &[f.at(7), f.at(2)]),
        result(9, &[f.at(6)]),
    ]);
    let plan = ready(f.plan(1, 1));

    let left = f.left(std::slice::from_ref(&plan));

    assert_eq!(ranges(&left.plans), [(5, 6), (9, 9)]);
    assert!(left.plans.iter().all(|c| c.copy) && !plan.copy);
    assert_eq!(left.plans[0].held, 2);
    assert_eq!(left.plans[0].tombstone.reason, "purged");
    assert_eq!(left.possible, []);
}

/// SEC-31, I1: a person, the model, a web page or any other tool's output
/// may name a purged event as well, or a copy of one. That line may hold
/// no copy, or more than one, so it stays, and its address is told.
#[test]
fn a_line_that_names_a_purged_event_without_being_its_recall_result_stays_and_is_told() {
    let mut f = fixture();
    let named = envelope(&[f.at(1)]);
    let unparsed = NewEvent {
        kind: EventKind::UnparsedLine,
        ..holding(12, Provenance::Unparsed, &named)
    };
    let held = f.at(2).full(&RoomId::derive(&[1; 32], &[1; 16]));
    let page = transcript::envelope(&json!([{"address": held, "content": named}]));
    f.append(&[
        holding(5, Provenance::User, &named),
        holding(6, Provenance::Assistant, &named),
        holding(7, Provenance::ToolCall, &named),
        holding(8, Provenance::HarnessText, &named),
        holding(9, Provenance::ToolResult("Bash".to_owned()), &named),
        holding(10, Provenance::Web, &named),
        holding(11, Provenance::Mcp("other".to_owned()), &named),
        unparsed,
        // A recall result of a page that names the event itself.
        holding(13, own(), &page),
        holding(14, own(), &named),
        holding(15, Provenance::Web, &envelope(&[f.at(14)])),
        holding(16, Provenance::Web, &envelope(&[f.at(2)])),
    ]);
    let plan = ready(f.plan(1, 1));

    let left = f.left(std::slice::from_ref(&plan));

    assert_eq!(ranges(&left.plans), [(14, 14)]);
    let told: Vec<u64> = left.possible.iter().map(|a| a.seq.get()).collect();
    assert_eq!(told, [5, 6, 7, 8, 9, 10, 11, 12, 13, 15]);
}

#[test]
fn a_line_the_purge_takes_already_is_told_as_no_possible_copy() {
    let mut f = fixture();
    let named = envelope(&[f.at(4)]);
    f.append(&[holding(5, Provenance::Web, &named)]);
    let plan = ready(f.plan(4, 5));

    let left = f.left(std::slice::from_ref(&plan));

    assert_eq!(left, Copies::default());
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
    let quoting = holding(6, Provenance::Web, &envelope(&[f.at(1)]));
    f.append(&[result(5, &[f.at(1)]), quoting]);
    let plan = ready(f.plan(1, 1));

    let done = carry_out(&mut f.store, &f.node, &[plan], None, &[], &mut OsEntropy).unwrap();

    assert_eq!((done.erased, done.copies, done.unread), (2, 1, 0));
    assert_eq!(done.possible_copies, [f.at(6)]);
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

/// SEC-31: with only prompt commitments left to erase, no copy is looked
/// for, so no line is read, a damaged one neither.
#[test]
fn a_purge_that_erases_no_event_reads_no_line_for_a_copy() {
    let mut f = fixture();
    let long = NewEvent {
        content: json!({"text": "x".repeat(9_000)}),
        ..line(5, EventKind::TranscriptLine)
    };
    f.append(&[long]);
    std::fs::remove_dir_all(f.payloads()).unwrap();
    let prompt = [("s".to_owned(), "p".to_owned())];

    let done = carry_out(&mut f.store, &f.node, &[], None, &prompt, &mut OsEntropy).unwrap();

    assert_eq!((done.erased, done.unread), (0, 0));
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

/// I6: a line whose text is no text names nothing that can be told.
#[test]
fn a_line_whose_text_is_no_string_is_counted_unread() {
    let mut f = fixture();
    let odd = NewEvent {
        content: json!({"text": {"parinn_envelope": {}}}),
        ..line(5, EventKind::TranscriptLine)
    };
    f.append(&[odd]);
    let plan = ready(f.plan(1, 1));

    let done = carry_out(&mut f.store, &f.node, &[plan], None, &[], &mut OsEntropy).unwrap();

    assert_eq!((done.erased, done.unread), (1, 1));
    assert_eq!(done.possible_copies, []);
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
    fn fill<'b>(
        &mut self,
        bytes: &'b mut [MaybeUninit<u8>],
    ) -> Result<&'b mut [u8], key::KeyError> {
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

/// OPS-07, I6: what an act owes the audit log is made of every range the
/// purge took, a copy's too, not of those the person named.
#[test]
fn an_act_owes_its_audit_entries_for_the_copies_the_purge_took_too() {
    let mut f = fixture();
    f.append(&[result(5, &[f.at(1)])]);
    let plan = ready(f.plan(1, 1));
    let act = event(&Act::CaptureOff, &mut OsEntropy).unwrap();
    let owes = |plans: &[Plan], _: store::Beside| -> Vec<store::Owing> {
        let owing = |p: &Plan| store::Owing {
            operation: "purge".to_owned(),
            detail: String::new(),
            range: Some(p.erase.first.to_string()),
            count: None,
            selected: None,
            copy: p.copy,
            policies: Vec::new(),
        };
        plans.iter().map(owing).collect()
    };

    let acted = Some(Behind::Act(act, &owes));
    let done = carry_out(&mut f.store, &f.node, &[plan], acted, &[], &mut OsEntropy).unwrap();

    let owed: Vec<_> = f.store.owed().unwrap();
    let act = done.act.unwrap();
    assert!(owed.iter().all(|o| o.by == store::OwedBy::Act(act)));
    let owed: Vec<_> = owed
        .into_iter()
        .map(|o| (o.entry.range, o.entry.copy))
        .collect();
    assert_eq!(
        owed,
        [(Some("1".to_owned()), false), (Some("5".to_owned()), true)]
    );
}

/// The line of what `landmark_list` answered: a landmark of events
/// `first` to `last` of the ingest seat, `purged` of them erased before.
fn landmark(f: &Fixture, n: u8, (first, last): (u64, u64), purged: u64) -> NewEvent {
    let room = RoomId::derive(&[1; 32], &[1; 16]);
    let range = format!("{}-{last}", f.at(first).full(&room));

    holding(
        n,
        own(),
        &transcript::landmarks(&json!([{"address_range": range, "purged": purged}])),
    )
}

/// SEC-31: a landmark names tools and files of any event of its range.
#[test]
fn a_recorded_landmark_goes_with_any_event_of_its_range() {
    let mut f = fixture();
    let web = NewEvent {
        provenance: Provenance::Web,
        ..landmark(&f, 9, (1, 4), 0)
    };
    f.append(&[
        landmark(&f, 5, (1, 4), 0),
        landmark(&f, 6, (3, 4), 0),
        landmark(&f, 7, (1, 1), 0),
        // A copy of a copy.
        landmark(&f, 8, (5, 7), 0),
        web,
    ]);
    let plan = ready(f.plan(2, 2));

    let left = f.left(std::slice::from_ref(&plan));

    assert_eq!(ranges(&left.plans), [(5, 5), (8, 8)]);
    assert_eq!(left.possible, [f.at(9)], "it may quote the landmark");
    let other = ready(f.plan(4, 4));
    assert_eq!(ranges(&f.copies(&[other])), [(5, 6), (8, 8)]);
}

/// I1: a landmark derived after a purge holds nothing of what that one
/// erased, so a purge over that event again leaves it, and a later one of another
/// event takes it.
#[test]
fn a_landmark_derived_after_a_purge_stays_until_more_of_its_range_goes() {
    let mut f = fixture();
    let plan = ready(f.plan(2, 2));
    carry_out(&mut f.store, &f.node, &[plan], None, &[], &mut OsEntropy).unwrap();
    f.append(&[
        landmark(&f, 5, (2, 4), 1),
        landmark(&f, 6, (2, 4), 0),
        // It would go if event 2, which lies outside its range, counted.
        landmark(&f, 7, (1, 1), 1),
    ]);

    // It begins before the first two landmarks' range, and erases event 1 alone.
    let again = ready(f.plan(1, 2));
    let left = f.left(&[again]);
    assert_eq!(ranges(&left.plans), [(6, 6)]);
    assert_eq!(left.possible, []);

    let more = ready(f.plan(4, 4));
    assert_eq!(ranges(&f.copies(&[more])), [(5, 6)]);

    // One derived between two purges and recorded only after both still goes
    // with a purge that erases nothing new of its range.
    let fourth = ready(f.plan(4, 4));
    carry_out(&mut f.store, &f.node, &[fourth], None, &[], &mut OsEntropy).unwrap();
    f.append(&[landmark(&f, 8, (2, 4), 1)]);
    let again = ready(f.plan(1, 2));
    assert_eq!(ranges(&f.copies(&[again])), [(8, 8)]);
}

/// A range of another writer's log holds nothing of the one purged.
#[test]
fn a_recorded_landmark_of_another_writer_stays() {
    let mut f = fixture();
    let room = RoomId::derive(&[1; 32], &[1; 16]);
    let of = |n: u8| {
        let first = Address::new(WriterId::derive(&[n; 32]), seq(1));
        json!({"address_range": format!("{}-4", first.full(&room)), "purged": 0})
    };
    // Some writer among them sorts after the one purged.
    let others: Vec<_> = (1..=9).map(of).collect();
    f.append(&[holding(5, own(), &transcript::landmarks(&json!(others)))]);

    let left = f.left(&[ready(f.plan(2, 2))]);

    assert_eq!((ranges(&left.plans), left.possible), (vec![], vec![]));
}
