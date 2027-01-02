use key::random::OsEntropy;
use record::id::{RoomId, SeatId, Seq, WriterId};
use serde_json::json;
use store::Store;
use testkit::TempDir;

use super::*;
use crate::act::{Act, Class, acts, record, record_in};
use crate::home::Home;
use crate::node_identity::IdentitySource;
use crate::pin::tests::{add, edit_of, intent_in, recorded, unpin_of};
use crate::pin::{self, ADD, pins};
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

/// The one writer of these tests, among those that hold pins.
fn writers() -> PinWriters {
    PinWriters([(writer().writer, writer())].into())
}

/// The pins that qualify by `acts`, of one writer.
fn restoring_by(acts: &[Recorded]) -> Vec<Pin> {
    by_acts(acts.iter(), pins(acts), &writers())
}

/// The pins that qualify by `acts`, each as the seq of its adding act
/// and the seq of the version it restores by.
fn qualify(acts: &[Recorded]) -> Vec<(u64, u64)> {
    restoring_by(acts)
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

        restoring_by(&[&edited[..], &[act]].concat())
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

/// `act` as one of `class`.
fn of_class(class: Class, act: Recorded) -> Recorded {
    Recorded { class, ..act }
}

#[test]
fn a_cut_quarantine_or_a_release_that_names_no_selector_changes_nothing() {
    let unread = json!({"selector": {"by": "nothing"}});
    let cut = |seq, content| of_class(Class::Cut, recorded(seq, quarantine::ADD, content));
    let acts = [
        add(1, "constraint"),
        cut(2, unread.clone()),
        cut(3, json!({})),
        quarantine(4, Class::Widening, &range(1, 1)),
        recorded(5, quarantine::RELEASE, unread),
        recorded(6, quarantine::RELEASE, json!({})),
    ];

    assert_eq!(qualify(&acts[..3]), [(1, 1)]);
    assert!(qualify(&acts).is_empty());
}

/// I5: no one can tell what a widening quarantine whose selector does not
/// read covers, so no version escapes it until a release names its act.
#[test]
fn a_widening_quarantine_whose_selector_does_not_read_excludes_every_version() {
    for unread in [json!({"selector": {"by": "nothing"}}), json!({})] {
        let add_unread = recorded(2, quarantine::ADD, unread.clone());
        let acts = [
            add(1, "constraint"),
            of_class(Class::Widening, add_unread),
            add(3, "intent"),
            recorded(4, quarantine::RELEASE, unread),
            release(5, &range(1, 1)),
            release(6, &range(2, 2)),
        ];

        assert_eq!(qualify(&acts[..1]), [(1, 1)]);
        assert!(qualify(&acts[..5]).is_empty());
        assert_eq!(qualify(&acts).len(), 2);
    }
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
    let restoring = restoring_by(&acts);
    let removed_by = |selector: Selector| {
        let pins = removed_from_restore_block(&restoring, &selector, &writers());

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
            seen: Vec::new(),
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

/// A node, a room its principal created and the writer of this node's
/// device seat there.
struct InRoom {
    f: Fixture,
    room: RoomId,
    writer: WriterId,
}

fn in_room() -> InRoom {
    let mut f = fixture();
    let created = f
        .node
        .create_room(&f.home, &mut f.store, "release", &mut OsEntropy)
        .unwrap();

    InRoom {
        room: created.room,
        writer: created.writer,
        f,
    }
}

impl InRoom {
    fn act(&mut self, act: &Act) -> Address {
        record_in(
            &mut self.f.store,
            &self.f.node,
            self.writer,
            act,
            &[],
            &mut OsEntropy,
        )
        .unwrap()
    }

    /// Adds a pin of `text` to the created room.
    fn pin(&mut self, text: &str) -> Address {
        self.act(&Act::PinAdd {
            room: self.room.to_string(),
            pin_type: "constraint".to_owned(),
            priority: 1,
            text: text.to_owned(),
        })
    }

    fn edit(&mut self, pin: Address, text: &str) -> Address {
        let text = text.to_owned();

        self.act(&Act::PinEdit { pin, text })
    }

    /// Quarantines what `selector` matches, as an act of `class`, in the
    /// personal room.
    fn quarantine(&mut self, class: Class, selector: Selector) {
        let (store, node) = (&self.f.store, &self.f.node);
        let acts = pin::acts(store, node).unwrap();
        let (listed, writers) = (pins(&acts), PinWriters::of(store, &acts).unwrap());
        let seen = seen_elsewhere(&listed, &selector, &writers, node.device_writer());

        self.f.act(&Act::QuarantineAdd {
            selector,
            reason: String::new(),
            class,
            seen,
        });
    }

    /// The texts of the pins of every room that qualify now, which a copy
    /// of the store tells too.
    fn texts(&self) -> Vec<String> {
        let (store, node) = (&self.f.store, &self.f.node);
        let acts = pin::acts(store, node).unwrap();
        let found = qualifying(store, node, &acts).unwrap();
        let seat = store.seat(node.device_writer()).unwrap().unwrap();
        assert_eq!(qualifying_in_copy(store, &seat).unwrap(), found.to_vec());

        found.iter().map(|p| p.text.clone()).collect()
    }
}

/// The one act at `address`.
fn only(address: Address) -> Selector {
    Selector::Range {
        writer: address.writer,
        first: address.seq,
        last: address.seq,
    }
}

/// PIN-10: a quarantine, which the personal room holds whatever it names,
/// reaches the pins of every other room too.
#[test]
fn a_pin_of_another_room_restores_by_its_newest_version_no_quarantine_excludes() {
    let mut r = in_room();
    r.f.pin("Never push to main");
    let pin = r.pin("one");
    let second = r.edit(pin, "two");
    assert_eq!(r.texts(), ["Never push to main", "two"]);

    r.quarantine(Class::Widening, only(second));
    assert_eq!(r.texts(), ["Never push to main", "one"]);

    r.quarantine(Class::Widening, Selector::Room(r.room));
    r.pin("recorded after it");
    assert_eq!(r.texts(), ["Never push to main"]);
}

/// SEC-12: a cut quarantine removes no version that restores, whichever
/// room holds the pin, and none recorded after it.
#[test]
fn a_cut_quarantine_spares_what_restores_in_another_room_and_what_is_recorded_later() {
    let mut r = in_room();
    let pin = r.pin("one");
    let second = r.edit(pin, "two");
    r.quarantine(Class::Cut, Selector::Room(r.room));
    assert_eq!(r.texts(), ["two"]);

    let third = r.edit(pin, "three");
    r.pin("recorded after it");
    assert_eq!(r.texts(), ["three", "recorded after it"]);

    r.quarantine(Class::Widening, only(third));
    assert_eq!(r.texts(), ["two", "recorded after it"]);
    r.quarantine(Class::Widening, only(second));
    assert_eq!(r.texts(), ["recorded after it"], "one is excluded as well");
}

/// A version the quarantine had not seen in another room, as it was
/// recorded in the same moment, counts as recorded after it, and so does
/// each one of a room it names none of.
#[test]
fn a_cut_quarantine_covers_no_version_of_another_room_it_had_not_seen() {
    let held = [add(1, "constraint"), edit_of(2, 1, "two")];
    let elsewhere = WriterId::derive(&[9; 32]);
    let under = |seen: serde_json::Value| {
        let mut cut = quarantine(1, Class::Cut, &every_act());
        if !seen.is_null() {
            cut.content["seen"] = seen;
        }
        let mut acts = [cut, quarantine(2, Class::Widening, &range(2, 2))];
        for act in &mut acts {
            act.writer = elsewhere;
        }
        let found = by_acts(acts.iter(), pins(&held), &writers());

        found.iter().map(|p| p.current.get()).collect::<Vec<_>>()
    };
    let at =
        |writer: WriterId, seq| json!([Address::new(writer, Seq::new(seq).unwrap()).to_string()]);
    let holder = writer().writer;

    assert!(under(at(holder, 2)).is_empty(), "it had seen both");
    for seen in [at(holder, 1), at(elsewhere, 2), json!([])] {
        assert_eq!(under(seen.clone()), [1], "{seen}");
    }
    // It may have seen any version where what it names does not read (I5).
    // and where it names nothing at all, as each cut one says what it saw.
    for damaged in [json!(["x", 1]), json!([1]), json!(2), json!(null)] {
        assert!(under(damaged.clone()).is_empty(), "{damaged}");
    }
}

/// I6: a quarantine, or a release of one, that does not read whole is
/// counted, as it may exclude less or more than its principal asked.
#[test]
fn a_quarantine_that_does_not_read_whole_is_counted() {
    let mut r = in_room();
    let device = r.f.node.device_writer();
    let add = Act::QuarantineAdd {
        selector: every_act(),
        reason: String::new(),
        class: Class::Cut,
        seen: Vec::new(),
    };
    let whole = crate::act::event(&add, &mut OsEntropy).unwrap().content;
    let (mut seen, mut selector) = (whole.clone(), whole.clone());
    let mut without = whole.clone();
    without.as_object_mut().unwrap().remove("seen").unwrap();
    seen["seen"] = json!(["x"]);
    selector["selector"] = json!("x");
    let mut release = selector.clone();
    release["act"] = json!(quarantine::RELEASE);
    let count = |r: &InRoom| {
        let acts = pin::acts(&r.f.store, &r.f.node).unwrap();
        unreadable_quarantine_acts(&r.f.store, &r.f.node, &acts).unwrap()
    };
    r.f.pin("no quarantine");
    record_content(&mut r, device, whole);
    assert_eq!(count(&r), 0);

    for damaged in [seen, selector, release, without] {
        record_content(&mut r, device, damaged);
    }
    assert_eq!(count(&r), 4);

    r.f.change_node_identity();
    assert_eq!(count(&r), 4, "those of a replaced seat still take effect");
}

#[test]
fn a_cut_quarantine_names_the_newest_version_of_the_pins_it_matches_in_each_other_room() {
    let mut r = in_room();
    let (first, second) = (r.pin("one"), r.pin("two"));
    let edited = r.edit(first, "one again");
    r.f.pin("the personal room's");
    let acts = pin::acts(&r.f.store, &r.f.node).unwrap();
    let writers = PinWriters::of(&r.f.store, &acts).unwrap();
    let own = r.f.node.device_writer();
    let seen = |selector: Selector| seen_elsewhere(&pins(&acts), &selector, &writers, own);

    assert_eq!(seen(Selector::Room(r.room)), [edited]);
    assert_eq!(seen(only(second)), [second]);
    assert_eq!(seen(only(first)), [edited], "a version it matches or not");
    assert!(seen(Selector::Room(r.f.node.personal_room())).is_empty());
}

/// A version whose writer no seat tells is one no selector is known to
/// miss.
#[test]
fn a_version_of_a_writer_no_seat_tells_is_matched_by_every_selector() {
    let pin = &pins(&[add(1, "constraint")])[0];
    let other = Selector::Flag("other".to_owned());

    assert!(PinWriters::default().matches(&other, pin, pin.current));
    assert!(!writers().matches(&other, pin, pin.current));
}

/// REC-24: each device key a node identity change replaced leaves its pins
/// in whichever room, and the device key in use has none of them.
#[test]
fn the_pins_under_replaced_device_keys_are_counted_in_every_room() {
    let mut r = in_room();
    let left = |r: &InRoom| pin::under_replaced_keys(&r.f.store, &r.f.node).unwrap();
    r.pin("of the created room");
    let unpinned = r.pin("unpinned since");
    r.act(&Act::PinUnpin { pin: unpinned });
    r.f.pin("of the personal room");
    assert_eq!(left(&r), 0, "each is a pin of the device key in use");

    r.f.change_node_identity();
    r.f.pin("under the second device key");
    assert_eq!(left(&r), 2);

    r.f.change_node_identity();
    assert_eq!(left(&r), 3);
}

/// Records the principal act that says `content` in the log of `writer`.
fn record_content(r: &mut InRoom, writer: WriterId, content: serde_json::Value) {
    let act = Act::QuarantineRelease {
        selector: Selector::Writer(writer),
    };
    let mut event = crate::act::event(&act, &mut OsEntropy).unwrap();
    event.content = content;
    r.f.store.append(writer, &[event]).unwrap();
}

#[test]
fn the_pins_of_the_personal_room_and_of_the_rooms_asked_for_qualify_with_no_key_of_the_node() {
    let mut r = in_room();
    r.f.pin("everywhere");
    let (room, writer) = (r.room, r.writer);
    let pinned = json!({"act": ADD, "room": room.to_string(), "pin_type": "constraint",
                        "priority": 1, "text": "in the room"});
    record_content(&mut r, writer, pinned);
    let (store, node) = (&r.f.store, &r.f.node);
    let of = |rooms: &[RoomId]| -> Vec<String> {
        let rooms = rooms.iter().copied().collect();
        let found = qualifying_in(store, node.this(), node.device_writer(), &rooms).unwrap();
        found.iter().map(|p| p.text.clone()).collect()
    };

    assert_eq!(of(&[]), ["everywhere"]);
    assert_eq!(of(&[room]), ["everywhere", "in the room"]);
}
