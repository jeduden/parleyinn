use std::collections::BTreeMap;

use key::KeyError;
use key::random::OsEntropy;
use record::event::Provenance;
use record::id::{Seq, WriterId};
use store::{Stored, StoredSeat};

use super::super::tests::{Copy, Fixture, fixture, range, ready, refused};
use super::super::{Planned, verify_copy};
use super::*;
use crate::act::{
    Class, PRINCIPAL_SURFACE, ResidualRisk, accepted_settings, acts, standing_risk_acceptance,
};
use crate::origin::{self, Origin};
use crate::pin;
use crate::purge::Scope;
use crate::quarantine::{QuarantineSet, Selector, device_writers};

/// Everything the record in `store` holds: its seats and its logs.
fn whole(store: &Store) -> (Vec<StoredSeat>, BTreeMap<WriterId, Vec<Stored>>) {
    let writers = store.writers().unwrap();
    let logs = writers.iter().map(|w| (*w, store.log(*w).unwrap()));

    (store.seats().unwrap(), logs.collect())
}

/// Carries out `plan` of `copy` at `node`, `verify` of the home passing.
fn carried_out(node: &mut Fixture, copy: &Copy, plan: &Plan) -> Done {
    let done = carry_out(
        &mut node.store,
        &node.node,
        &copy.store,
        plan,
        &mut OsEntropy,
    );

    done.unwrap().unwrap()
}

/// Restores `copy` at `node` as the principal does: plans it, then
/// carries it out.
fn restored(node: &mut Fixture, copy: &Copy) -> Done {
    let plan = ready(node.plan(copy));

    carried_out(node, copy, &plan)
}

fn event(store: &Store, address: Address) -> Stored {
    store.event(address).unwrap().unwrap()
}

#[test]
fn every_event_of_another_node_is_held_as_it_was_and_the_record_verifies() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let empty = b.run_seat(1);
    b.purge_range(range(b.ingest.writer, 2, 2));
    let before = whole(&a.store);
    let copy = b.copy();
    verify_copy(&copy.store).unwrap();

    let done = restored(&mut a, &copy);

    let (seats, mut logs) = whole(&a.store);
    let mut own = logs.remove(&a.node.device_writer()).unwrap();
    let recorded = own.split_off(4);
    let at: Vec<Address> = recorded.iter().map(|s| s.link.header.address).collect();
    assert_eq!(
        at[..],
        [&[done.act][..], &done.arrivals].concat(),
        "nothing else"
    );
    logs.insert(a.node.device_writer(), own);
    let (theirs, their_logs) = whole(&b.store);
    let mut both = before.1;
    both.extend(their_logs);
    assert_eq!(logs, both);
    assert_eq!(seats.len(), before.0.len() + theirs.len());
    assert!(seats.contains(&empty));
    let report = verify(&a.store, &a.node.device().public()).unwrap();
    assert_eq!(report.writers, 5);
}

#[test]
fn the_act_names_each_range_and_an_arrival_event_says_how_it_came() {
    let (mut a, b) = (fixture("a"), fixture("b"));
    let copy = b.copy();
    let plan = ready(a.plan(&copy));

    let done = carried_out(&mut a, &copy, &plan);

    let act = event(&a.store, done.act);
    let device = a.node.device_writer();
    assert_eq!(done.act, Address::new(device, Seq::new(5).unwrap()));
    assert_eq!(act.link.header.provenance, Provenance::Operator);
    assert_eq!(
        act.content.unwrap(),
        json!({
            "act": "backup_restore",
            "class": "widening",
            "principal_surface": PRINCIPAL_SURFACE,
            "ranges": plan.ranges(),
        })
    );
    let ranges = &plan.reinstated.ranges;
    assert_eq!((ranges.len(), done.arrivals.len()), (2, 2));
    for (range, at) in ranges.iter().zip(&done.arrivals) {
        let Reinstate {
            writer,
            first,
            last,
        } = *range;
        let name = format!("{writer}:{first}-{last}");
        assert!(plan.ranges().contains(&name), "{name}");
        let arrival = event(&a.store, *at);
        let header = &arrival.link.header;
        assert_eq!(
            (header.kind, &header.provenance),
            (EventKind::Arrival, &Provenance::Structural)
        );
        let headers = b.store.headers_digest(writer, first, last).unwrap();
        assert_eq!(
            arrival.content.unwrap(),
            json!({
                "writer": writer.to_string(),
                "first": first.get(),
                "last": last.get(),
                "headers": headers.to_string(),
                "arrived": "peer",
            })
        );
    }
}

#[test]
fn a_reinstated_writer_reads_peer_and_none_of_its_acts_takes_effect_here() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let selector = Selector::Provenance(Provenance::Web);
    let quarantine = Act::QuarantineAdd {
        selector: selector.clone(),
        reason: "suspect content".to_owned(),
        class: Class::Cut,
    };
    a.act(&quarantine);
    b.act(&quarantine);
    b.act(&Act::QuarantineRelease { selector });
    b.pin("constraint", "b's own");
    b.act(&Act::RiskAcceptanceRecord {
        risks: [ResidualRisk::R1].into(),
    });
    b.act(&Act::ConfigurationAccept {
        digest: record::digest::Digest::of(&[b"c"]),
        settings: json!({"some.setting": 1}),
    });
    let key = a.node.device().public();
    let before = origin::derive(&a.store, &key).unwrap();
    let own = acts(&a.store, &a.node).unwrap();

    let done = restored(&mut a, &b.copy());

    let origins = origin::derive(&a.store, &key).unwrap();
    assert_eq!(origins[&b.node.device_writer()], Origin::Peer);
    assert_eq!(origins[&b.ingest.writer], Origin::Peer);
    for (writer, origin) in before {
        assert_eq!(origins[&writer], origin);
    }
    let mut held = acts(&a.store, &a.node).unwrap();
    assert_eq!(
        held.pop().map(|a| (a.writer, a.seq)),
        Some((done.act.writer, done.act.seq))
    );
    assert_eq!(held, own);
    assert!(pin::pins(&held).is_empty());
    assert_eq!(standing_risk_acceptance(&held), None);
    assert_eq!(accepted_settings(&held), None);
    let devices = device_writers(&a.store, a.node.personal_room()).unwrap();
    let set = QuarantineSet::load(&a.store, &devices).unwrap();
    assert_eq!(set.active().len(), 1, "b's release releases nothing here");
}

#[test]
fn a_second_backup_restore_of_a_copy_writes_nothing() {
    let (mut a, b) = (fixture("a"), fixture("b"));
    let copy = b.copy();
    let first = ready(a.plan(&copy));
    assert!(!first.reinstates_nothing());
    carried_out(&mut a, &copy, &first);
    let held = whole(&a.store);

    let again = ready(a.plan(&copy));
    let carried = carry_out(&mut a.store, &a.node, &copy.store, &again, &mut OsEntropy);

    assert!(again.reinstates_nothing());
    assert_eq!((again.events, again.already_held), (0, 7));
    assert_eq!(
        carried.unwrap_err().to_string(),
        "the copy holds nothing to reinstate"
    );
    assert_eq!(whole(&a.store), held);
}

#[test]
fn a_later_copy_adds_to_what_is_held_and_leaves_what_was_purged_here_purged() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    restored(&mut a, &b.copy());
    let writer = b.ingest.writer;
    a.purge_range(range(writer, 1, 2));
    b.append("a fourth line");
    let copy = b.copy();
    let plan = ready(a.plan(&copy));
    assert_eq!(plan.ranges(), [format!("{writer}:4-4")]);

    let done = carried_out(&mut a, &copy, &plan);

    assert_eq!(done.arrivals.len(), 1);
    let log = a.store.log(writer).unwrap();
    let kept: Vec<bool> = log.iter().map(|s| s.content.is_some()).collect();
    assert_eq!(kept, [false, false, true, true]);
    verify(&a.store, &a.node.device().public()).unwrap();
}

#[test]
fn a_range_of_arrival_events_alone_is_recorded_with_none() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    restored(&mut a, &b.copy());
    let c = fixture("c").copy();
    // What a backup restore stopped after its act would leave next.
    let device = b.node.device_writer();
    let whole_range = ready(b.plan(&c)).reinstated.ranges[0];
    let arrived = arrival(&c.store, &whole_range, &mut OsEntropy).unwrap();
    b.store.append(device, &[arrived.unwrap()]).unwrap();
    let copy = b.copy();
    let plan = ready(a.plan(&copy));
    assert_eq!(plan.ranges(), [format!("{device}:5-5")]);

    let done = carried_out(&mut a, &copy, &plan);

    assert!(done.arrivals.is_empty());
    let act = event(&a.store, done.act).content.unwrap();
    assert_eq!(act["ranges"], json!(plan.ranges()));
    let last = a.store.log(a.node.device_writer()).unwrap().pop().unwrap();
    assert_eq!(last.link.header.address, done.act);
}

#[test]
fn a_node_that_reinstated_a_backup_is_itself_backed_up_and_reinstated() {
    let (mut a, mut b, mut c) = (fixture("a"), fixture("b"), fixture("c"));
    let (first, second) = (b.copy(), c.copy());
    restored(&mut b, &second);
    restored(&mut c, &first);
    for node in [&mut b, &mut c] {
        let origins = origin::derive(&node.store, &node.node.device().public()).unwrap();
        let kept = origins.iter().map(|(w, o)| (*w, o.as_str().to_owned()));
        node.store.replace_origins(&kept.collect()).unwrap();
    }

    // Each copy holds both device seats, and its origins check under the
    // key of the node it was taken of alone: one of the two is tried last.
    let copy = b.copy();
    let report = verify_copy(&copy.store).unwrap();
    verify_copy(&c.copy().store).unwrap();
    restored(&mut a, &copy);

    assert_eq!(report.writers, 4);
    let origins = origin::derive(&a.store, &a.node.device().public()).unwrap();
    let peers = origins.values().filter(|o| **o == Origin::Peer).count();
    assert_eq!(peers, 4);
}

#[test]
fn a_node_whose_identity_changed_is_reinstated_under_both_its_keys() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    restored(&mut a, &b.copy());
    let first = b.node.device_writer();
    b.moves_to("another machine");
    let run = b.run_seat(1).writer;
    b.write(run, "after the change");
    let copy = b.copy();
    verify_copy(&copy.store).unwrap();

    let done = restored(&mut a, &copy);

    assert_eq!(
        done.arrivals.len(),
        2,
        "the new device seat's and the run's"
    );
    let origins = origin::derive(&a.store, &a.node.device().public()).unwrap();
    for writer in [first, b.node.device_writer(), b.ingest.writer, run] {
        assert_eq!(origins[&writer], Origin::Peer);
    }
    assert_eq!(origins[&a.ingest.writer], Origin::Ingested);
}

#[test]
fn a_home_that_would_not_verify_is_left_as_it_was() {
    let (mut a, b) = (fixture("a"), fixture("b"));
    a.sql(&format!(
        "UPDATE events SET content = '{{\"text\":\"other\"}}' WHERE seq = 2 AND writer = '{}'",
        a.ingest.writer
    ));
    let copy = b.copy();
    let plan = ready(a.plan(&copy));
    let before = whole(&a.store);

    let failed = carry_out(&mut a.store, &a.node, &copy.store, &plan, &mut OsEntropy);

    let e = failed.unwrap().unwrap_err();
    assert_eq!(e.class(), "content", "{e}");
    assert_eq!(whole(&a.store), before);
}

#[test]
fn a_refused_writer_that_nothing_cites_keeps_no_other_from_being_reinstated() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let mut other = b.twin("b");
    b.append("reinstated here");
    restored(&mut a, &b.copy());
    let seat = other.ingest_seat();
    other.append("offered");
    let copy = other.copy();
    let plan = ready(a.plan(&copy));
    assert_eq!(plan.refused_segments.len(), 1);
    let held = a.store.log(b.ingest.writer).unwrap();

    let done = carried_out(&mut a, &copy, &plan);

    assert_eq!(done.arrivals.len(), 1);
    assert_eq!(a.store.seat(seat.writer).unwrap(), Some(seat));
    assert_eq!(a.store.log(b.ingest.writer).unwrap(), held);
}

#[test]
fn a_seat_whose_certificate_record_is_refused_is_not_reinstated_without_it() {
    let (mut a, mut b) = (fixture("a"), fixture("b"));
    let mut rolled_back = b.twin("b");
    b.pin("fact", "held here");
    restored(&mut a, &b.copy());
    let certified = rolled_back.run_seat(1);
    let copy = rolled_back.copy();
    let plan = ready(a.plan(&copy));
    assert_eq!(plan.refused_segments.len(), 1, "b's device seat");
    assert_eq!(plan.reinstated.seats, [certified]);
    assert!(plan.rooms.is_empty(), "no event to recall in its room");
    let before = whole(&a.store);

    let failed = carry_out(&mut a.store, &a.node, &copy.store, &plan, &mut OsEntropy);

    let e = failed.unwrap().unwrap_err();
    assert_eq!(e.class(), "seat", "{e}");
    assert_eq!(whole(&a.store), before);
}

#[test]
fn a_purge_or_a_quarantine_taken_since_the_plan_stops_it() {
    let (a, mut b) = (fixture("a"), fixture("b"));
    b.ingest_run("session-9");
    let copy = b.copy();
    let plan = ready(a.plan(&copy));
    let web = Provenance::Web;
    let purged = |a: &mut Fixture| a.purge(&Scope::Provenance(web.clone()));
    let quarantined = |a: &mut Fixture| {
        a.act(&Act::QuarantineAdd {
            selector: Selector::run("session-9").unwrap(),
            reason: "a bad run".to_owned(),
            class: Class::Cut,
        })
    };
    let acts: [&dyn Fn(&mut Fixture) -> Address; 2] = [&purged, &quarantined];
    for act in acts {
        let mut a = a.twin("a");
        act(&mut a);
        let before = whole(&a.store);

        let stopped = carry_out(&mut a.store, &a.node, &copy.store, &plan, &mut OsEntropy);

        assert_eq!(
            stopped.unwrap_err().to_string(),
            "a purge or quarantine act taken here since it was planned refuses this backup \
             restore: run parinn backup restore again"
        );
        assert_eq!(whole(&a.store), before);
        assert_eq!(refused(a.plan(&copy)).len(), 1);
    }
}

#[test]
fn a_backup_restore_that_fails_changes_nothing() {
    struct Dry;
    impl Entropy for Dry {
        fn fill(&mut self, _: &mut [u8]) -> Result<(), KeyError> {
            Err(KeyError::Entropy("dry".to_owned()))
        }
    }
    let (mut a, b) = (fixture("a"), fixture("b"));
    let copy = b.copy();
    let plan = ready(a.plan(&copy));
    let before = whole(&a.store);
    let mut past = plan.clone();
    past.reinstated.ranges[0].last = Seq::new(9).unwrap();

    let dry = carry_out(&mut a.store, &a.node, &copy.store, &plan, &mut Dry);
    let lacking = carry_out(&mut a.store, &a.node, &copy.store, &past, &mut OsEntropy);

    assert!(matches!(dry, Err(AdminError::Key(_))));
    assert!(matches!(
        lacking,
        Err(AdminError::Store(StoreError::NotInCopy { .. }))
    ));
    assert_eq!(whole(&a.store), before);
    assert!(matches!(a.plan(&copy), Planned::Ready(p) if *p == plan));
}
