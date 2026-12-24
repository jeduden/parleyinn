use std::collections::BTreeSet;

use super::super::plan;
use super::super::tests::{Copy, Fixture, fixture, range, ready, refused};
use super::*;

/// The refused segment of `copy` that holds `writer`'s events `first` to
/// `last`.
fn refused_segment(
    copy: &Store,
    writer: WriterId,
    [first, last]: [u64; 2],
    reason: SegmentRefusalReason,
) -> RefusedSegment {
    let segment = copy
        .segments(writer)
        .unwrap()
        .into_iter()
        .find(|s| [s.first.get(), s.last.get()] == [first, last])
        .unwrap();

    RefusedSegment::new(copy, segment, reason).unwrap()
}

#[test]
fn a_node_this_one_holds_nothing_of_is_reinstated_whole() {
    let (a, b) = (fixture("a"), fixture("b"));

    let plan = ready(a.plan(&b.copy()));

    let mut whole = [
        range(b.node.device_writer(), 1, 4),
        range(b.ingest.writer, 1, 3),
    ];
    whole.sort_by_key(|r| r.writer);
    assert_eq!(plan.reinstated.ranges, whole);
    assert_eq!(plan.reinstated.seats, b.store.seats().unwrap());
    assert_eq!((plan.events, plan.already_held), (7, 0));
    assert!(plan.refused_segments.is_empty() && plan.offered.is_empty());
}

#[test]
fn a_copy_of_this_node_itself_is_already_held() {
    let mut a = fixture("a");
    let copy = a.copy();
    a.append("later");

    let plan = ready(a.plan(&copy));

    assert_eq!(
        plan,
        Plan {
            already_held: 7,
            ..Plan::default()
        }
    );
}

#[test]
fn a_later_copy_adds_only_what_follows_the_newest_event_held() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    a.reinstate(&b.copy());
    b.append("a fourth line");
    b.append("a fifth line");

    let plan = ready(a.plan(&b.copy()));

    assert_eq!(plan.reinstated.ranges, [range(b.ingest.writer, 4, 5)]);
    assert!(plan.reinstated.seats.is_empty());
    assert_eq!((plan.events, plan.already_held), (2, 7));
}

/// VIEW-09: a person recalls the events by the room they lie in. The copy
/// of a node that made a backup restore holds more rooms than its own.
#[test]
fn every_room_that_gains_an_event_is_named_whoever_holds_its_seats() {
    let (mut a, mut b, c) = (fixture("a"), fixture("b"), fixture("c"));
    b.reinstate(&c.copy());
    let (rooms, held) = ([&b, &c].map(|f| f.node.personal_room()), b.copy());
    assert_eq!(ready(a.plan(&held)).rooms, BTreeSet::from(rooms));

    a.reinstate(&held);
    b.append("a fourth line");
    let later = ready(a.plan(&b.copy()));

    assert!(later.reinstated.seats.is_empty());
    assert_eq!(later.rooms, BTreeSet::from([rooms[0]]));
}

#[test]
fn a_seat_with_no_event_is_reinstated_as_it_is() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    a.reinstate(&b.copy());
    let seat = b.ingest_seat();

    let plan = ready(a.plan(&b.copy()));

    // The certificate record in b's device seat is the one new event.
    let device = b.node.device_writer();
    assert_eq!(plan.reinstated.seats, [seat]);
    assert_eq!(plan.reinstated.ranges, [range(device, 5, 5)]);
}

/// Whose seat it is cannot be told, so it is not read as another node's.
#[test]
fn a_writer_whose_seat_certificate_does_not_read_stops_the_plan() {
    let (a, b) = (fixture("a"), fixture("b"));
    let writer = b.ingest.writer;
    let copy = b.copy().changed(&format!(
        "UPDATE seats SET certificate = '{{}}' WHERE writer = '{writer}'"
    ));

    let e = plan(&a.store, &a.node, &copy.store).unwrap_err();

    assert_eq!(e.to_string(), "malformed seat certificate: no room");
}

#[test]
fn events_this_node_lacks_of_a_writer_its_own_key_certified_are_refused() {
    let mut a = fixture("a");
    let rolled_back = a.twin("a");
    a.append("a fourth line");
    a.append("a fifth line");
    let copy = a.copy();

    let plan = ready(rolled_back.plan(&copy));

    // The first of its two segments; the later one chains to it.
    let claims = SegmentRefusalReason::ClaimsWriterOfThisNode;
    let segment = refused_segment(&copy.store, a.ingest.writer, [4, 4], claims);
    assert_eq!(plan.refused_segments, [segment]);
    assert_eq!(plan.reinstated, Default::default());
    assert_eq!((plan.events, plan.already_held), (0, 7));
    assert!(plan.offered.is_empty());
}

#[test]
fn a_second_event_at_one_seq_refuses_the_segment_that_holds_it() {
    let mut a = fixture("a");
    let mut other = a.twin("a");
    a.append("held here");
    other.append("offered");
    other.append("offered after it");
    other.store.merge_closed_segments().unwrap();
    let copy = other.copy();

    let plan = ready(a.plan(&copy));

    // One segment holds the writer's five events, three of them held.
    let second = SegmentRefusalReason::SecondEventAtOneSeq;
    let segment = refused_segment(&copy.store, a.ingest.writer, [1, 5], second);
    assert_eq!(plan.refused_segments, [segment]);
    assert_eq!(plan.reinstated, Default::default());
    assert_eq!((plan.events, plan.already_held), (0, 7));
    let forks = a.store.refuse_forks(&plan.offered).unwrap();
    let at: Vec<_> = forks.iter().map(|f| (f.writer, f.first.get())).collect();
    assert_eq!(at, [(a.ingest.writer, 4)]);
}

#[test]
fn a_second_event_at_one_seq_of_another_node_refuses_that_writer_alone() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let mut other = b.twin("b");
    b.append("reinstated here");
    a.reinstate(&b.copy());
    let seat = other.ingest_seat();
    // Last, so that no event of its room cites it.
    other.append("offered");
    let copy = other.copy();

    let plan = ready(a.plan(&copy));

    let second = SegmentRefusalReason::SecondEventAtOneSeq;
    let segment = refused_segment(&copy.store, b.ingest.writer, [4, 4], second);
    assert_eq!(plan.refused_segments, [segment]);
    assert_eq!(plan.reinstated.seats, [seat]);
    assert_eq!(
        plan.reinstated.ranges,
        [range(b.node.device_writer(), 5, 5)]
    );
}

#[test]
fn a_writer_of_the_personal_room_another_key_certified_refuses_the_whole() {
    let mut a = fixture("a");
    let clone = a.twin("another machine");
    assert_eq!(clone.node.personal_room(), a.node.personal_room());
    a.append("a fourth line");
    let seat = a.ingest_seat();

    // The clone's new device key certified none of a's seats: it lacks an
    // event of one and holds another not at all.
    let mut writers = [a.node.device_writer(), a.ingest.writer, seat.writer];
    writers.sort();
    let causes = writers.map(|writer| Refusal::PersonalRoom { writer });
    assert_eq!(refused(clone.plan(&a.copy())), causes);

    // And a holds neither the clone's device seat nor its events.
    let writer = clone.node.device_writer();
    assert_eq!(
        refused(a.plan(&clone.copy())),
        [Refusal::PersonalRoom { writer }]
    );
}

#[test]
fn a_seat_of_this_node_with_no_event_refuses_the_whole() {
    let mut a = fixture("a");
    let rolled_back = a.twin("a");
    let writer = a.ingest_seat().writer;

    assert_eq!(
        refused(rolled_back.plan(&a.copy())),
        [Refusal::PersonalRoom { writer }]
    );
}

#[test]
fn another_seat_certificate_for_a_writer_held_here_refuses_the_whole() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let writer = a.run_seat(1).writer;
    assert_eq!(b.run_seat(1).writer, writer, "one seat key, two nodes");

    assert_eq!(refused(a.plan(&b.copy())), [Refusal::OtherSeat { writer }]);
}

#[test]
fn a_copy_no_check_passed_fails_rather_than_leave_a_writer_out() {
    let (a, b) = (fixture("a"), fixture("b"));
    let writer = b.ingest.writer;
    let seatless = b
        .copy()
        .changed(&format!("DELETE FROM seats WHERE writer = '{writer}'"));
    let mut later = fixture("c");
    let rolled_back = later.twin("c");
    later.append("a fourth line");
    let untiled = later.copy().changed("DELETE FROM segments");

    let seat = plan_error(&a, &seatless);
    let segment = plan_error(&rolled_back, &untiled);

    assert_eq!(
        seat,
        format!("the store is corrupt: no seat of writer {writer}")
    );
    assert_eq!(
        segment,
        format!(
            "the stored event {}:4 is corrupt: no segment holds it",
            later.ingest.writer
        )
    );
}

/// Why planning a backup restore of `copy` at `node` fails.
fn plan_error(node: &Fixture, copy: &Copy) -> String {
    super::super::plan(&node.store, &node.node, &copy.store)
        .unwrap_err()
        .to_string()
}
