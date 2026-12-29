use key::random::OsEntropy;
use record::event::Provenance;
use store::Reinstate;

use super::super::carry_out::{Stopped, carry_out};
use super::super::tests::{ONE_SLOT, fixture, range, ready, refused};
use super::*;
use crate::act::{Act, Class};
use crate::purge::Scope;
use crate::quarantine::Selector;

fn added(selector: &Selector) -> Act {
    Act::QuarantineAdd {
        selector: selector.clone(),
        reason: "suspect content".to_owned(),
        class: Class::Cut,
        seen: Vec::new(),
    }
}

fn released(selector: &Selector) -> Act {
    Act::QuarantineRelease {
        selector: selector.clone(),
    }
}

#[test]
fn a_quarantine_in_force_in_the_copy_refuses_the_whole_until_it_is_released_there() {
    let (a, mut b) = (fixture("a"), fixture("b"));
    let selector = Selector::Writer(b.ingest.writer);
    let act = b.act(&added(&selector));

    let held = refused(a.plan(&b.copy()));

    assert_eq!(held, [Refusal::QuarantineInForce { act }]);
    b.act(&released(&selector));
    ready(a.plan(&b.copy()));
}

#[test]
fn a_quarantine_whose_act_this_node_holds_refuses_nothing() {
    let mut a = fixture("a");
    let selector = Selector::Writer(a.ingest.writer);
    a.act(&added(&selector));
    let copy = a.copy();
    a.act(&released(&selector));

    // In force in the copy, released here since.
    ready(a.plan(&copy));
}

#[test]
fn a_quarantine_in_a_refused_segment_or_under_a_replaced_key_counts_too() {
    let mut a = fixture("a");
    let rolled_back = a.twin("a");
    let mut act = a.act(&added(&Selector::Writer(a.ingest.writer)));

    let lost = refused(rolled_back.plan(&a.copy()));

    assert_eq!(lost, [Refusal::QuarantineInForce { act }]);

    let (c, mut b) = (fixture("c"), fixture("b"));
    act = b.act(&added(&Selector::Writer(b.ingest.writer)));
    b.moves_to("another machine");
    assert_ne!(act.writer, b.node.device_writer());

    assert_eq!(
        refused(c.plan(&b.copy())),
        [Refusal::QuarantineInForce { act }]
    );
}

/// The cause that names events `first` to `last` of `writer`, none of
/// them a principal act.
fn purged(writer: WriterId, first: u64, last: u64) -> Refusal {
    let Reinstate {
        writer,
        first,
        last,
    } = range(writer, first, last);

    Refusal::PurgedInTheCopy {
        writer,
        first,
        last,
        author: None,
    }
}

#[test]
fn content_the_copy_purged_refuses_the_whole_until_it_is_purged_here() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    a.reinstate(&b.copy());
    let writer = b.ingest.writer;
    b.purge_range(range(writer, 1, 2));
    let copy = b.copy();

    let named = refused(a.plan(&copy));

    assert_eq!(named, [purged(writer, 1, 2)]);
    a.purge_range(range(writer, 1, 2));
    ready(a.plan(&copy));
}

/// Such a tombstone advises no purge. It stops the backup restore all the
/// same: the home would not pass `verify` with it.
#[test]
fn a_tombstone_that_does_not_read_is_passed_over_and_refused_before_the_commit() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    a.reinstate(&b.copy());
    b.purge_range(range(b.ingest.writer, 1, 2));
    let copy = b.copy().changed(
        "UPDATE events SET content = '{\"tombstone\":\"other\"}' WHERE kind = 'tombstone'",
    );
    let plan = ready(a.plan(&copy));
    let logs = |store: &Store| -> Vec<_> {
        let writers = store.writers().unwrap().into_iter();
        writers.map(|w| (w, store.log(w).unwrap())).collect()
    };
    let before = logs(&a.store);

    let stopped = carry_out(
        &mut a.store,
        &a.node,
        &copy.store,
        &plan,
        &[],
        &mut OsEntropy,
    );

    let why = stopped.unwrap_err().why;
    assert!(matches!(&why, Stopped::Unverified(_)), "{why:?}");
    assert!(
        why.to_string()
            .ends_with(" does not check: it holds no range, count and digest"),
        "{why}"
    );
    assert_eq!(logs(&a.store), before, "no act and no event more");
}

#[test]
fn the_ranges_named_are_each_contiguous_and_still_held_here() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    b.append("a fourth line");
    a.reinstate(&b.copy());
    let writer = b.ingest.writer;
    b.purge_range(range(writer, 1, 1));
    b.purge_range(range(writer, 1, 4));

    // Two tombstones, one range.
    assert_eq!(refused(a.plan(&b.copy())), [purged(writer, 1, 4)]);

    a.purge_range(range(writer, 2, 2));

    let named = refused(a.plan(&b.copy()));
    assert_eq!(named, [purged(writer, 1, 1), purged(writer, 3, 4)]);
}

#[test]
fn a_principal_act_the_copy_purged_names_its_author_to_purge_here() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let act = b.act(&added(&Selector::Writer(b.ingest.writer)));
    b.act(&released(&Selector::Writer(b.ingest.writer)));
    a.reinstate(&b.copy());
    let seat = b.store.seat(act.writer).unwrap().unwrap().seat;
    b.purge(&Scope::Author(seat));
    let copy = b.copy();

    let named = refused(a.plan(&copy));

    let last = act.seq.next().unwrap();
    assert_eq!(
        named,
        [Refusal::PurgedInTheCopy {
            writer: act.writer,
            first: act.seq,
            last,
            author: Some(seat),
        }]
    );
    a.purge(&Scope::Author(seat));
    ready(a.plan(&copy));
}

/// LANE-35: only a purge of its room or author erases a create room act.
#[test]
fn a_create_room_act_the_copy_purged_names_its_author_to_purge_here() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let created = b.room("release");
    a.reinstate(&b.copy());
    b.purge(&Scope::Room(created.room));
    let copy = b.copy();

    let named = refused(a.plan(&copy));

    assert_eq!(
        named,
        [Refusal::PurgedInTheCopy {
            writer: created.writer,
            first: Seq::FIRST,
            last: Seq::FIRST,
            author: Some(created.seat),
        }]
    );
    a.purge(&Scope::Author(created.seat));
    ready(a.plan(&copy));
}

#[test]
fn a_tombstone_over_another_event_than_the_one_held_here_advises_no_purge() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let mut other = b.twin("b");
    b.append("held here");
    a.reinstate(&b.copy());
    other.append("offered");
    other.purge_range(range(b.ingest.writer, 4, 4));

    let named = refused(a.plan(&other.copy()));

    // The purge act cites the event the tombstone names.
    let lacking = Refusal::CitesLackingEvent {
        citing: Address::new(b.node.device_writer(), Seq::new(5).unwrap()),
        cited: Address::new(b.ingest.writer, Seq::new(4).unwrap()),
    };
    assert_eq!(named, [lacking]);
}

#[test]
fn an_event_that_cites_a_refused_one_refuses_the_whole_once_for_each_writer_cited() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let [first, second] = [b.ingest.writer, b.ingest_seat().writer];
    let device = b.node.device_writer();
    let mut other = b.twin("b");
    b.append("held here");
    b.write(second, "held here");
    a.reinstate(&b.copy());
    other.append("offered");
    other.write(second, "offered");
    // Each of the two device events cites both writers' newest.
    let pin = other.pin("fact", "cites both");
    other.append("offered after it");
    other.pin("fact", "cites one of them again");

    let named = refused(a.plan(&other.copy()));

    assert_eq!(pin.writer, device);
    let mut lacking = [(first, 4), (second, 1)].map(|(writer, seq)| Refusal::CitesLackingEvent {
        citing: pin,
        cited: Address::new(writer, Seq::new(seq).unwrap()),
    });
    lacking.sort_by_key(|r| r.key());
    assert_eq!(named, lacking);
}

/// A purge act of `scope` that erased nothing here.
fn purge_of(scope: &str) -> Act {
    Act::Purge {
        ranges: Vec::new(),
        scope: Some(scope.to_owned()),
        reason: None,
    }
}

#[test]
fn a_purge_here_whose_scope_covers_what_would_be_reinstated_refuses_the_whole() {
    let (mut a, b) = (fixture("a"), fixture("b"));
    let scope = Scope::Provenance(Provenance::Web);
    let act = a.purge(&scope);
    let copy = b.copy();

    let covered = refused(a.plan(&copy));

    let covers = Refusal::PurgedHere {
        act,
        scope: Some(scope),
    };
    assert_eq!(covered, [covers]);
    // What the node took under an earlier device key counts too.
    a.moves_to("another machine");
    assert_eq!(refused(a.plan(&copy)), covered);
}

#[test]
fn a_purge_here_that_covers_nothing_of_the_copy_refuses_nothing() {
    let (mut a, b) = (fixture("a"), fixture("b"));
    a.act(&purge_of("provenance user"));
    a.act(&purge_of("before 2026-03-01"));
    a.act(&purge_of(&format!("room {}", a.node.personal_room())));
    a.act(&purge_of("run session-9"));
    a.purge_range(range(a.ingest.writer, 1, 3));

    ready(a.plan(&b.copy()));

    let act = a.act(&purge_of("before 2026-04-01"));
    let covered = refused(a.plan(&b.copy()));
    let scope = Some(Scope::before("2026-04-01").unwrap());
    assert_eq!(covered, [Refusal::PurgedHere { act, scope }]);
}

#[test]
fn a_purge_here_that_the_copy_holds_the_act_of_refuses_nothing() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    a.purge(&Scope::Provenance(Provenance::Web));
    b.reinstate(&a.copy());

    // Taken after the purge, so what it holds is not what was purged.
    ready(a.plan(&b.copy()));
}

#[test]
fn a_purge_here_whose_scope_does_not_read_refuses_the_whole() {
    let (mut a, b) = (fixture("a"), fixture("b"));
    let earlier = a.copy();
    let act = a.act(&purge_of("everything there is"));

    let unread = refused(a.plan(&b.copy()));

    assert_eq!(unread, [Refusal::PurgedHere { act, scope: None }]);
    // It covers nothing where nothing would be reinstated.
    ready(a.plan(&earlier));
}

#[test]
fn a_purge_of_a_room_here_lets_a_copy_in_once_the_room_was_purged_there_too() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    a.reinstate(&b.copy());
    let scope = Scope::Room(b.node.personal_room());
    let act = a.purge(&scope);
    b.append("a fourth line");

    let covered = refused(a.plan(&b.copy()));

    let covers = Refusal::PurgedHere {
        act,
        scope: Some(scope.clone()),
    };
    assert_eq!(covered, [covers]);
    b.purge(&scope);
    ready(a.plan(&b.copy()));
}

/// I5: the seat a run joined a room with records that run too.
#[test]
fn a_run_quarantined_here_by_name_refuses_the_seat_it_joined_a_room_with() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let run = b.run_seat(ONE_SLOT[0]);
    b.record_run(&run, "session-9");
    let joined = b.join_a_room(&run);
    a.act(&added(&Selector::run("session-9").unwrap()));

    let by_name = refused(a.plan(&b.copy()));

    let mut covered = [run.writer, joined.writer].map(|writer| Refusal::QuarantinedRun {
        run: "session-9".to_owned(),
        writer,
    });
    if run.writer > joined.writer {
        covered.reverse();
    }
    assert_eq!(by_name, covered);
}

#[test]
fn a_run_quarantined_here_by_name_refuses_the_whole_until_its_writer_is() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    b.ingest_run("session-9/agent-1");
    let copy = b.copy();
    let run = Selector::run("session-9/agent-1").unwrap();
    a.act(&added(&run));
    a.act(&added(&Selector::Provenance(Provenance::Web)));

    let by_name = refused(a.plan(&copy));

    let writer = b.ingest.writer;
    let covered = Refusal::QuarantinedRun {
        run: "session-9/agent-1".to_owned(),
        writer,
    };
    assert_eq!(by_name, [covered]);
    for selector in [
        Selector::Writer(writer),
        Selector::Author(b.ingest.seat),
        Selector::Room(b.ingest.room),
    ] {
        a.act(&added(&selector));
        ready(a.plan(&copy));
        a.act(&released(&selector));
        assert_eq!(refused(a.plan(&copy)), by_name);
    }
    a.act(&released(&run));
    ready(a.plan(&copy));
}

#[test]
fn a_run_quarantined_here_that_the_copy_adds_nothing_to_refuses_nothing() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    b.ingest_run("session-9/agent-1");
    a.reinstate(&b.copy());
    a.act(&added(&Selector::run("session-9/agent-1").unwrap()));

    ready(a.plan(&b.copy()));

    b.append("a fourth line");
    assert_eq!(refused(a.plan(&b.copy())).len(), 1);
}

#[test]
fn a_writer_that_shares_a_slot_with_one_held_here_refuses_the_whole() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let [held, offered] = [a.run_seat(ONE_SLOT[0]), b.run_seat(ONE_SLOT[1])].map(|s| s.writer);
    assert_eq!(slot_of(held), slot_of(offered));

    // A writer takes a slot with its first event.
    ready(a.plan(&b.copy()));
    a.write(held, "held here");
    ready(a.plan(&b.copy()));
    b.write(offered, "offered");

    let shared = Refusal::SharedIndexSlot {
        writer: offered,
        with: held,
    };
    assert_eq!(refused(a.plan(&b.copy())), [shared]);
}

#[test]
fn two_writers_of_the_copy_that_share_a_slot_refuse_the_whole() {
    let (a, mut b) = (fixture("a"), fixture("b"));
    let mut writers = ONE_SLOT.map(|seed| b.run_seat(seed).writer);
    writers.sort();
    b.write(writers[0], "one");
    ready(a.plan(&b.copy()));
    b.write(writers[1], "the other");

    let shared = Refusal::SharedIndexSlot {
        writer: writers[1],
        with: writers[0],
    };
    assert_eq!(refused(a.plan(&b.copy())), [shared]);
}
