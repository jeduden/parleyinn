use key::random::OsEntropy;
use record::id::{RoomId, SeatId, Seq, WriterId};
use serde_json::json;
use store::Store;
use testkit::TempDir;

use super::*;
use crate::act::{Act, Class, acts, record};
use crate::home::Home;
use crate::node_identity::IdentitySource;
use crate::pin::tests::{add, edit_of, intent_in, recorded, unpin_of};
use crate::pin::{ADD, pins};
use crate::purge::{Scope, Selected, carry_out, select};
use crate::quarantine;
use crate::tests::{CountingFrom, STARTS};

/// The writer whose acts these tests write, of a device seat.
fn writer() -> WriterFacts {
    let room = RoomId::derive(&[0; 32], &[0; 16]);

    WriterFacts {
        writer: WriterId::derive(&[0; 32]),
        room,
        seat: SeatId::derive(&room, &[0; 32]),
        run: None,
    }
}

/// The acts `first` to `last` of that writer.
fn range(first: u64, last: u64) -> Selector {
    Selector::Range {
        writer: writer().writer,
        first: Seq::new(first).unwrap(),
        last: Seq::new(last).unwrap(),
    }
}

/// Every act of that writer, later ones included.
fn every_act() -> Selector {
    Selector::Writer(writer().writer)
}

/// The act at `seq` that quarantines what `selector` matches, taken as an
/// act of `class`.
fn quarantine(seq: u64, class: Class, selector: &Selector) -> Recorded {
    let content = json!({"selector": selector.to_value()});

    Recorded {
        class,
        ..recorded(seq, quarantine::ADD, content)
    }
}

fn release(seq: u64, selector: &Selector) -> Recorded {
    let content = json!({"selector": selector.to_value()});

    recorded(seq, quarantine::RELEASE, content)
}

/// The pins that qualify by `acts`, each as the seq of its adding act
/// and the seq of the version it restores by.
fn qualify(acts: &[Recorded]) -> Vec<(u64, u64)> {
    by_acts(acts.iter(), &writer())
        .iter()
        .map(|p| (p.seq.get(), p.current.get()))
        .collect()
}

#[test]
fn only_pins_of_a_type_that_restores_qualify_in_the_pin_list_s_order() {
    let acts = [
        add(1, "fact"),
        add(2, "constraint"),
        add(3, "verdict"),
        add(4, "preference"),
        intent_in(5, "r", "Ship CSV export"),
    ];

    assert_eq!(qualify(&acts), [(5, 5), (2, 2), (4, 4)]);
}

#[test]
fn a_pin_restores_by_its_newest_version_no_quarantine_excludes() {
    let edited = [add(1, "constraint"), edit_of(2, 1, "two")];
    let under = |selector: Selector| {
        let act = quarantine(3, Class::Widening, &selector);

        qualify(&[&edited[..], &[act]].concat())
    };

    assert_eq!(qualify(&edited), [(1, 2)]);
    assert_eq!(under(range(1, 1)), [(1, 2)]);
    assert_eq!(under(range(2, 2)), [(1, 1)]);
    assert!(under(range(1, 2)).is_empty());
}

#[test]
fn a_pin_restores_as_it_stood_at_the_version_it_restores_by() {
    let edited = [
        add(1, "constraint"),
        edit_of(2, 1, "two"),
        edit_of(3, 1, "three"),
    ];
    let under = |selector: Selector| {
        let act = quarantine(4, Class::Widening, &selector);

        by_acts(edited.iter().chain([&act]), &writer())
    };

    assert_eq!(under(range(3, 3)), pins(&edited[..2]));
    assert_eq!(under(range(2, 3)), pins(&edited[..1]));
}

#[test]
fn a_release_takes_back_every_quarantine_of_its_selector_and_no_other() {
    let (both, second) = (range(1, 2), range(2, 2));
    let acts = [
        add(1, "constraint"),
        edit_of(2, 1, "two"),
        quarantine(3, Class::Widening, &both),
        quarantine(4, Class::Cut, &both),
        quarantine(5, Class::Widening, &second),
        release(6, &both),
        release(7, &second),
    ];

    assert!(qualify(&acts[..5]).is_empty());
    assert_eq!(qualify(&acts[..6]), [(1, 1)]);
    assert_eq!(qualify(&acts), [(1, 2)]);
}

#[test]
fn a_widening_quarantine_excludes_the_versions_recorded_after_it_too() {
    let acts = [
        add(1, "constraint"),
        quarantine(2, Class::Widening, &every_act()),
        edit_of(3, 1, "two"),
        add(4, "preference"),
    ];

    assert_eq!(qualify(&acts[..1]), [(1, 1)]);
    assert!(qualify(&acts).is_empty());
}

/// SEC-12: a version recorded after a cut quarantine leaves a restore
/// block only through a widening one.
#[test]
fn a_version_recorded_after_a_cut_quarantine_restores_until_a_widening_one() {
    let acts = [
        quarantine(1, Class::Cut, &every_act()),
        add(2, "constraint"),
        edit_of(3, 2, "two"),
        quarantine(4, Class::Widening, &every_act()),
    ];

    assert_eq!(qualify(&acts[..2]), [(2, 2)]);
    assert_eq!(qualify(&acts[..3]), [(2, 3)]);
    assert!(qualify(&acts).is_empty());
}

/// SEC-12, OWN-11: a cut act needs no risk acceptance, so whatever it
/// names, and whatever another process recorded meanwhile, it removes no
/// version that restores.
#[test]
fn a_cut_quarantine_spares_the_version_each_pin_restores_by() {
    let acts = [
        add(1, "constraint"),
        edit_of(2, 1, "two"),
        add(3, "preference"),
        quarantine(4, Class::Cut, &every_act()),
    ];

    assert_eq!(qualify(&acts), [(1, 2), (3, 3)]);
}

#[test]
fn an_earlier_version_a_cut_quarantine_covers_does_not_come_back_to_restore() {
    let (first, second) = (range(1, 1), range(2, 2));
    let acts = [
        add(1, "constraint"),
        edit_of(2, 1, "two"),
        quarantine(3, Class::Cut, &first),
        quarantine(4, Class::Widening, &second),
        release(5, &first),
    ];

    assert_eq!(qualify(&acts[..3]), [(1, 2)]);
    assert!(qualify(&acts[..4]).is_empty());
    assert_eq!(qualify(&acts), [(1, 1)]);
}

#[test]
fn a_version_two_quarantines_exclude_stays_excluded_until_both_are_released() {
    let second = range(2, 2);
    let acts = [
        add(1, "constraint"),
        edit_of(2, 1, "two"),
        quarantine(3, Class::Widening, &second),
        // The pin restores by its version 1 now, so this spares that one.
        quarantine(4, Class::Cut, &every_act()),
        release(5, &second),
        release(6, &every_act()),
    ];

    assert_eq!(qualify(&acts[..4]), [(1, 1)]);
    assert_eq!(qualify(&acts[..5]), [(1, 1)]);
    assert_eq!(qualify(&acts), [(1, 2)]);
}

#[test]
fn a_cut_quarantine_excludes_each_version_of_a_pin_that_did_not_restore() {
    let acts = [
        add(1, "constraint"),
        edit_of(2, 1, "two"),
        quarantine(3, Class::Widening, &range(1, 2)),
        quarantine(4, Class::Cut, &every_act()),
        release(5, &range(1, 2)),
    ];

    assert!(qualify(&acts).is_empty());
}

/// PIN-10: the intent restores by an earlier version as any pin does. A
/// quarantine changes no pin list (SEC-12), so the room still has its
/// intent and takes no second one (LANE-35).
#[test]
fn a_quarantined_intent_restores_by_an_earlier_version_and_a_second_stays_void() {
    let second_intent = intent_in(4, "r", "another");
    let edited = [
        intent_in(1, "r", "Ship CSV export"),
        edit_of(2, 1, "Ship CSV export this week"),
    ];
    let under = |selector: &Selector| {
        let act = quarantine(3, Class::Widening, selector);

        [&edited[..], &[act, second_intent.clone()]].concat()
    };

    assert_eq!(qualify(&under(&range(2, 2))), [(1, 1)]);
    let whole = under(&range(1, 2));
    assert!(qualify(&whole).is_empty());
    assert_eq!(pins(&whole), pins(&edited));
}

#[test]
fn an_unpinned_pin_does_not_come_back_with_its_quarantine_s_release() {
    let acts = [
        add(1, "constraint"),
        quarantine(2, Class::Widening, &range(1, 1)),
        unpin_of(3, 1),
        release(4, &range(1, 1)),
    ];

    assert!(qualify(&acts).is_empty());
}

#[test]
fn a_quarantine_or_release_that_names_no_selector_changes_nothing() {
    let unread = json!({"selector": {"by": "nothing"}});
    let acts = [
        add(1, "constraint"),
        recorded(2, quarantine::ADD, unread.clone()),
        recorded(3, quarantine::ADD, json!({})),
        quarantine(4, Class::Widening, &range(1, 1)),
        recorded(5, quarantine::RELEASE, unread),
        recorded(6, quarantine::RELEASE, json!({})),
    ];

    assert_eq!(qualify(&acts[..3]), [(1, 1)]);
    assert!(qualify(&acts).is_empty());
}

#[test]
fn a_pin_act_whose_content_holds_a_selector_is_no_quarantine() {
    let mut held = add(1, "constraint");
    held.content["selector"] = range(1, 1).to_value();

    assert_eq!(held.name, ADD);
    assert_eq!(qualify(&[held]), [(1, 1)]);
}

#[test]
fn a_quarantine_removes_from_a_restore_block_the_pins_that_restore_by_a_version_it_covers() {
    let acts = [
        add(1, "constraint"),
        edit_of(2, 1, "two"),
        add(3, "preference"),
        add(4, "fact"),
    ];
    let restoring = by_acts(acts.iter(), &writer());
    let removed_by = |selector: Selector| {
        let pins = removed_from_restore_block(&restoring, &selector, &writer());

        pins.iter().map(|p| p.seq.get()).collect::<Vec<_>>()
    };

    assert!(removed_by(range(1, 1)).is_empty(), "an earlier version");
    assert_eq!(removed_by(range(2, 2)), [1]);
    assert_eq!(removed_by(every_act()), [1, 3]);
    assert!(removed_by(range(4, 4)).is_empty(), "a fact never restores");
}

struct Fixture {
    dir: TempDir,
    home: Home,
    store: Store,
    node: Node,
    /// How often the node's identity changed.
    changes: usize,
}

/// A node that has just started.
fn fixture() -> Fixture {
    let dir = TempDir::new().unwrap();
    let machine = dir.path().join("machine-id");
    std::fs::write(&machine, "first").unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![machine]));
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut CountingFrom(STARTS[0])).unwrap();

    Fixture {
        dir,
        home,
        store,
        node,
        changes: 0,
    }
}

impl Fixture {
    fn act(&mut self, act: &Act) {
        record(&mut self.store, &self.node, act, &[], &mut OsEntropy).unwrap();
    }

    fn pin(&mut self, text: &str) {
        self.act(&Act::PinAdd {
            room: self.node.personal_room().to_string(),
            pin_type: "constraint".to_owned(),
            priority: 1,
            text: text.to_owned(),
        });
    }

    /// Quarantines the personal room, as an act of `class`.
    fn quarantine_the_room(&mut self, class: Class) {
        let selector = Selector::Room(self.node.personal_room());

        self.act(&Act::QuarantineAdd {
            selector,
            reason: String::new(),
            class,
        });
    }

    /// Starts the home on another machine, so its node identity changes: a
    /// new device seat replaces its own (REC-24).
    fn change_node_identity(&mut self) {
        self.changes += 1;
        let (machine, entropy) = (self.dir.path().join("machine-id"), STARTS[self.changes]);
        std::fs::write(machine, format!("machine {}", self.changes)).unwrap();
        self.node = Node::open(&self.home, &mut self.store, &mut CountingFrom(entropy)).unwrap();
    }

    /// Releases the quarantine of the personal room.
    fn release_the_room(&mut self) {
        let selector = Selector::Room(self.node.personal_room());

        self.act(&Act::QuarantineRelease { selector });
    }

    /// Purges the personal room: the principal acts of each of its device
    /// seats lose their text (ADM-07).
    fn purge_the_room(&mut self) {
        let scope = Scope::Room(self.node.personal_room());
        let Selected::Ready(chosen) = select(&self.store, &scope).unwrap() else {
            panic!("the room holds nothing to purge");
        };
        let plans = &chosen.plans;
        carry_out(
            &mut self.store,
            &self.node,
            plans,
            None,
            &[],
            &mut OsEntropy,
        )
        .unwrap();
    }

    /// The texts of the pins that qualify now.
    fn texts(&self) -> Vec<String> {
        let acts = acts(&self.store, &self.node).unwrap();

        qualifying(&self.store, &self.node, &acts)
            .unwrap()
            .iter()
            .map(|p| p.text.clone())
            .collect()
    }

    /// The texts of the pins that qualify, told from the store alone, as
    /// of a copy.
    fn texts_in_a_copy(&self) -> Vec<String> {
        let seat = self.store.seat(self.node.device_writer()).unwrap().unwrap();
        let pins = qualifying_in_copy(&self.store, &seat).unwrap();

        pins.into_iter().map(|p| p.text).collect()
    }
}

#[test]
fn a_node_s_pins_qualify_until_a_widening_quarantine_of_its_personal_room() {
    let mut f = fixture();
    assert!(f.texts().is_empty());

    f.pin("Never push to main");
    assert_eq!(f.texts(), ["Never push to main"]);

    f.quarantine_the_room(Class::Widening);
    assert!(f.texts().is_empty());
}

#[test]
fn a_widening_quarantine_from_a_device_seat_since_replaced_stays_in_force() {
    let mut f = fixture();
    f.pin("Never push to main");
    f.quarantine_the_room(Class::Widening);
    f.change_node_identity();
    f.pin("Run the tests first");

    assert!(f.texts().is_empty());
    assert!(f.texts_in_a_copy().is_empty());

    f.release_the_room();
    assert_eq!(f.texts(), ["Run the tests first"]);
    assert_eq!(f.texts_in_a_copy(), f.texts());
}

/// The acts of replaced device seats count in the order the node identity
/// changes put those seats, so a quarantine released in one and added
/// again in a later one is in force.
#[test]
fn a_quarantine_a_later_replaced_device_seat_added_again_is_in_force() {
    let mut f = fixture();
    f.quarantine_the_room(Class::Widening);
    f.change_node_identity();
    f.release_the_room();
    f.change_node_identity();
    f.quarantine_the_room(Class::Widening);
    f.change_node_identity();
    f.pin("Run the tests first");

    assert!(f.texts().is_empty());
}

/// ADM-07: a purge keeps what an act did in a tombstone, which lies in the
/// log of the device seat that purged, not of the one it replaced.
#[test]
fn a_purged_widening_quarantine_from_a_device_seat_since_replaced_stays_in_force() {
    let mut f = fixture();
    let replaced = f.node.device_writer();
    f.quarantine_the_room(Class::Widening);
    f.change_node_identity();
    f.purge_the_room();
    let quarantine = f.store.log(replaced).unwrap().pop().unwrap();
    assert!(quarantine.content.is_none(), "purged");

    f.pin("Run the tests first");

    assert!(f.texts().is_empty());
}

/// What a replaced device seat quarantined is not known when its acts do
/// not read, so which pins qualify is not told either.
#[test]
fn asking_which_pins_qualify_fails_when_the_acts_of_a_replaced_device_seat_do_not_read() {
    let mut f = fixture();
    let replaced = f.node.device_writer();
    f.quarantine_the_room(Class::Widening);
    f.change_node_identity();
    f.pin("Run the tests first");
    let conn = rusqlite::Connection::open(f.home.store()).unwrap();
    let damage = "UPDATE events SET content = CAST(x'FF' AS TEXT) \
                  WHERE writer = ?1 AND kind = 'principal_act'";
    assert_eq!(conn.execute(damage, [replaced.to_string()]).unwrap(), 1);
    let acts = acts(&f.store, &f.node).unwrap();
    assert_eq!(pins(&acts).len(), 1, "the node's own acts read");

    let failed = qualifying(&f.store, &f.node, &acts).unwrap_err();

    assert!(matches!(failed, AdminError::Store(_)), "{failed}");
}

#[test]
fn a_cut_quarantine_from_a_device_seat_since_replaced_excludes_no_later_pin() {
    let mut f = fixture();
    f.quarantine_the_room(Class::Cut);
    f.change_node_identity();
    f.pin("Run the tests first");

    assert_eq!(f.texts(), ["Run the tests first"]);
}
