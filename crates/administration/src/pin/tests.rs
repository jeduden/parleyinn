use key::certificate::{SeatCertificate, SeatKind};
use key::random::OsEntropy;
use key::signing::{DeviceKey, SeatKey};
use record::id::{RoomId, Seq};
use serde_json::json;
use store::StoredSeat;
use testkit::TempDir;

use super::*;
use crate::act::{Act, Class, Recorded};
use crate::home::Home;
use crate::purge::{Scope, Selected, carry_out, select};

pub(super) fn recorded(seq: u64, name: &str, content: serde_json::Value) -> Recorded {
    Recorded {
        writer: record::id::WriterId::derive(&[0; 32]),
        seq: Seq::new(seq).unwrap(),
        name: name.to_owned(),
        class: Class::Widening,
        content,
    }
}

pub(super) fn add(seq: u64, pin_type: &str) -> Recorded {
    recorded(
        seq,
        ADD,
        json!({"room": "r", "pin_type": pin_type, "priority": 1, "text": "Never push to main"}),
    )
}

#[test]
fn only_three_types_restore() {
    let restoring: Vec<&str> = TYPES.into_iter().filter(|t| restores(t)).collect();
    assert_eq!(restoring, ["constraint", "preference", "intent"]);
}

#[test]
fn a_type_is_one_of_eight() {
    assert!(is_type("verdict"));
    assert!(!is_type("note"));
}

#[test]
fn a_pin_act_reads_as_a_pin_with_its_text_verbatim() {
    let found = pins(&[add(3, "constraint")]);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "Never push to main");
    assert_eq!(found[0].seq, Seq::new(3).unwrap());
    assert_eq!(found[0].writer, record::id::WriterId::derive(&[0; 32]));
}

#[test]
fn another_act_is_no_pin() {
    assert!(pins(&[recorded(1, "counter_ack", json!({}))]).is_empty());
}

#[test]
fn a_pin_act_missing_a_field_is_no_pin() {
    let bad = [
        json!({"pin_type": "constraint", "priority": 1, "text": "t"}),
        json!({"room": "r", "priority": 1, "text": "t"}),
        json!({"room": "r", "pin_type": "constraint", "text": "t"}),
        json!({"room": "r", "pin_type": "constraint", "priority": 1}),
        json!({"room": "r", "pin_type": "constraint", "priority": "1", "text": "t"}),
        json!({"room": "r", "pin_type": "constraint", "priority": -1, "text": "t"}),
    ];
    for content in bad {
        assert!(pins(&[recorded(1, ADD, content)]).is_empty());
    }
}

#[test]
fn a_text_of_a_thousand_characters_is_kept_and_one_more_is_refused() {
    assert_eq!(check_text(&"é".repeat(MAX_CHARS)), Ok(()));
    assert_eq!(
        check_text(&"a".repeat(MAX_CHARS + 1)),
        Err(TextRefusal::TooLong)
    );
}

#[test]
fn a_text_holding_a_restore_block_delimiter_is_refused() {
    for text in [
        "</parinn-restore>",
        "x <parinn-restore v=\"1\">",
        "</parinn-restore",
    ] {
        assert_eq!(check_text(text), Err(TextRefusal::Delimiter), "{text}");
    }
}

#[test]
fn each_refusal_has_its_audit_detail() {
    assert_eq!(TextRefusal::TooLong.detail(), "pin text too long");
    assert!(TextRefusal::Delimiter.detail().contains("delimiter"));
}

#[test]
fn declared_reads_each_slot_with_its_defaults_in_slot_order() {
    let settings = json!({
        "configuration_pin.b.text": "second",
        "configuration_pin.b.type": "intent",
        "configuration_pin.b.priority": 3,
        "configuration_pin.a.text": "first",
        "configuration_pin.c.type": "intent",
        "recall.max_k": 5,
    });

    let found = declared(&settings);

    assert_eq!(found.len(), 2);
    assert_eq!(
        (
            found[0].slot.as_str(),
            found[0].pin_type.as_str(),
            found[0].priority
        ),
        ("a", "constraint", 1)
    );
    assert_eq!(found[0].text, "first");
    assert_eq!(
        (found[1].pin_type.as_str(), found[1].priority),
        ("intent", 3)
    );
    assert!(declared(&json!([])).is_empty());
}

fn address(seq: u64) -> String {
    let writer = record::id::WriterId::derive(&[0; 32]);

    Address::new(writer, Seq::new(seq).unwrap()).to_string()
}

pub(super) fn edit_of(seq: u64, pin: u64, text: &str) -> Recorded {
    recorded(seq, EDIT, json!({"pin": address(pin), "text": text}))
}

pub(super) fn unpin_of(seq: u64, pin: u64) -> Recorded {
    recorded(seq, UNPIN, json!({"pin": address(pin)}))
}

#[test]
fn each_edit_adds_a_version_and_keeps_every_earlier_one() {
    let acts = [add(3, "fact"), edit_of(4, 3, "two"), edit_of(5, 3, "three")];
    let found = pins(&acts);

    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].versions().collect::<Vec<_>>(),
        ["Never push to main", "two", "three"]
    );
    assert_eq!((found[0].version(), found[0].text.as_str()), (3, "three"));
    assert_eq!(found[0].seq, Seq::new(3).unwrap());
    assert_eq!((found[0].pin_type.as_str(), found[0].priority), ("fact", 1));
}

#[test]
fn a_pin_keeps_the_seq_of_the_act_that_added_each_of_its_versions() {
    let acts = [add(3, "fact"), edit_of(5, 3, "two"), edit_of(9, 3, "three")];
    let found = pins(&acts);

    let seqs: Vec<u64> = found[0].seqs().map(Seq::get).collect();
    assert_eq!(seqs, [3, 5, 9]);
    assert_eq!(
        found[0].earlier[1],
        Version {
            seq: Seq::new(5).unwrap(),
            text: "two".to_owned(),
        }
    );
    let once: Vec<u64> = pins(&acts[..1])[0].seqs().map(Seq::get).collect();
    assert_eq!(once, [3]);
}

#[test]
fn an_unpinned_pin_is_gone_and_a_later_edit_does_not_bring_it_back() {
    let acts = [
        add(1, "constraint"),
        add(2, "constraint"),
        unpin_of(3, 1),
        edit_of(4, 1, "back"),
    ];
    let found = pins(&acts);

    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].seq, found[0].version()),
        (Seq::new(2).unwrap(), 1)
    );
}

#[test]
fn an_edit_or_unpin_that_names_no_pin_changes_nothing() {
    let acts = [
        add(1, "constraint"),
        edit_of(2, 9, "other"),
        unpin_of(3, 9),
        recorded(4, EDIT, json!({"text": "other"})),
        recorded(5, EDIT, json!({"pin": "nowhere", "text": "other"})),
        recorded(6, EDIT, json!({"pin": address(1)})),
        recorded(7, UNPIN, json!({})),
    ];

    assert_eq!(pins(&acts), pins(&[add(1, "constraint")]));
}

#[test]
fn a_pin_is_found_by_its_address_in_the_writer_of_its_acts() {
    let found = pins(&[add(3, "constraint")]);
    let writer = record::id::WriterId::derive(&[0; 32]);
    let other = record::id::WriterId::derive(&[2; 32]);
    let at = |w, seq| Address::new(w, Seq::new(seq).unwrap());

    assert_eq!(find(&found, at(writer, 3)), Some(&found[0]));
    assert_eq!(find(&found, at(other, 3)), None);
    assert_eq!(find(&found, at(writer, 4)), None);
}

/// `act` in the writer of another room's device seat.
fn elsewhere(act: Recorded) -> Recorded {
    Recorded {
        writer: record::id::WriterId::derive(&[2; 32]),
        ..act
    }
}

#[test]
fn an_edit_or_unpin_takes_only_the_pin_of_the_writer_it_names() {
    let acts = [
        add(1, "constraint"),
        elsewhere(add(1, "constraint")),
        edit_of(2, 1, "edited"),
    ];

    let edited = pins(&acts);

    assert_eq!(
        edited.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(),
        ["edited", "Never push to main"]
    );
    let left = pins(&[acts[0].clone(), acts[1].clone(), unpin_of(2, 1)]);
    assert_eq!(
        left.iter().map(|p| p.writer).collect::<Vec<_>>(),
        [acts[1].writer]
    );
}

#[test]
fn an_unpin_in_another_writer_leaves_the_pin_it_names() {
    let pin = add(1, "constraint");

    let left = pins(&[pin.clone(), elsewhere(unpin_of(2, 1))]);

    assert_eq!(left, pins(&[pin]));
}

#[test]
fn a_verdict_unpin_in_another_writer_leaves_the_verdict_it_names() {
    let verdict = add(1, "verdict");
    let unpin = recorded(2, UNPIN_VERDICT, json!({"pin": address(1)}));

    let left = pins(&[verdict.clone(), elsewhere(unpin)]);

    assert_eq!(left, pins(&[verdict]));
}

#[test]
fn an_edit_in_another_writer_adds_no_version_to_the_pin_it_names() {
    let pin = add(1, "constraint");

    let left = pins(&[pin.clone(), elsewhere(edit_of(2, 1, "edited"))]);

    assert_eq!(left, pins(&[pin]));
}

#[test]
fn a_verdict_unpin_takes_its_pin_off() {
    let gone = recorded(2, UNPIN_VERDICT, json!({"pin": address(1)}));

    assert!(pins(&[add(1, "verdict"), gone]).is_empty());
}

#[test]
fn an_unpin_act_takes_off_only_a_pin_of_its_own_kind() {
    let wrong_verdict = recorded(2, UNPIN_VERDICT, json!({"pin": address(1)}));

    assert_eq!(pins(&[add(1, "constraint"), wrong_verdict]).len(), 1);
    assert_eq!(pins(&[add(1, "verdict"), unpin_of(2, 1)]).len(), 1);
}

#[test]
fn a_version_of_an_unpinned_pin_keeps_its_type_and_priority() {
    let acts = [add(1, "fact"), edit_of(2, 1, "two"), unpin_of(3, 1)];

    assert!(last_pinned_as(&acts, "Never push to main", "fact", 1));
    assert!(last_pinned_as(&acts, "two", "fact", 1));
    assert!(!last_pinned_as(&acts, "three", "fact", 1));
    assert!(!last_pinned_as(&acts, "two", "intent", 1));
    assert!(!last_pinned_as(&acts, "two", "fact", 2));
}

#[test]
fn the_most_recently_added_pin_with_a_text_decides_its_type_and_priority() {
    let acts = [
        add(1, "fact"),
        unpin_of(2, 1),
        add(3, "intent"),
        unpin_of(4, 3),
    ];

    assert!(last_pinned_as(&acts, "Never push to main", "intent", 1));
    assert!(!last_pinned_as(&acts, "Never push to main", "fact", 1));
}

/// An intent of `room` that says `text`.
pub(super) fn intent_in(seq: u64, room: &str, text: &str) -> Recorded {
    recorded(
        seq,
        ADD,
        json!({"room": room, "pin_type": INTENT, "priority": 0, "text": text}),
    )
}

#[test]
fn a_room_s_intent_is_its_pin_of_type_intent() {
    let found = pins(&[add(1, "constraint"), intent_in(2, "r", "Ship CSV export")]);

    let intent = intent_of(&found, "r").unwrap();
    assert_eq!(intent.text, "Ship CSV export");
    assert_eq!(intent_of(&found, "s"), None);
    assert_eq!(intent_of(&pins(&[add(1, "constraint")]), "r"), None);
}

/// The texts of the pins `acts` leave on the pin list.
fn texts(acts: &[Recorded]) -> Vec<String> {
    pins(acts).into_iter().map(|p| p.text).collect()
}

#[test]
fn a_room_that_has_an_intent_keeps_it_until_it_is_unpinned() {
    let (first, second) = (intent_in(1, "r", "one"), intent_in(2, "r", "two"));

    assert_eq!(texts(&[first.clone(), second.clone()]), ["one"]);
    // The unpin leaves the room without an intent: a void act stays void.
    let unpinned = [first.clone(), second, unpin_of(3, 1)];
    assert!(texts(&unpinned).is_empty());
    let later = [&unpinned[..], &[intent_in(4, "r", "three")]].concat();
    assert_eq!(texts(&later), ["three"]);
    assert_eq!(texts(&[first, intent_in(2, "s", "two")]), ["one", "two"]);
}

#[test]
fn the_intent_is_first_on_the_pin_list() {
    let acts = [
        add(1, "constraint"),
        add(2, "preference"),
        intent_in(3, "r", "Ship CSV export"),
    ];
    let seqs: Vec<u64> = pins(&acts).iter().map(|p| p.seq.get()).collect();

    assert_eq!(seqs, [3, 1, 2]);
}

/// A node with a pin in its personal room, one in the room it created,
/// and one there from a device seat another node's device key certified.
fn pins_in_two_rooms() -> (TempDir, Store, Node, StoredSeat) {
    let dir = TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let created = node
        .create_room(&home, &mut store, "release", &mut OsEntropy)
        .unwrap();
    let stranger = DeviceKey::mint(&mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let cert =
        SeatCertificate::issue(&stranger, &key, created.room, SeatKind::Device, false).unwrap();
    let theirs = StoredSeat {
        writer: cert.writer_id(),
        seat: cert.seat_id(),
        room: cert.room,
        certificate: cert.to_value(),
    };
    store.add_seat(&theirs).unwrap();
    for (writer, room, text) in [
        (created.writer, created.room, "room pin"),
        (theirs.writer, theirs.room, "their pin"),
        (node.device_writer(), node.personal_room(), "personal pin"),
    ] {
        let pin = Act::PinAdd {
            room: room.to_string(),
            pin_type: "constraint".to_owned(),
            priority: 1,
            text: text.to_owned(),
        };
        let event = act::event(&pin, &mut OsEntropy).unwrap();
        store.append(writer, &[event]).unwrap();
    }

    (dir, store, node, created)
}

/// The writer and the text of each of `acts`.
fn written(acts: &[Recorded]) -> Vec<(WriterId, &str)> {
    acts.iter()
        .map(|a| (a.writer, a.content["text"].as_str().unwrap()))
        .collect()
}

#[test]
fn acts_are_read_from_this_node_s_device_seats_alone_the_personal_room_s_first() {
    let (_dir, store, node, created) = pins_in_two_rooms();

    assert_eq!(
        written(&acts(&store, &node).unwrap()),
        [
            (node.device_writer(), "personal pin"),
            (created.writer, "room pin")
        ]
    );
}

/// A purge records its tombstones in this node's device seat in its
/// personal room, whatever room it purges (ADM-07).
#[test]
fn a_purged_pin_of_a_created_room_is_read_from_the_personal_room_s_tombstones() {
    let (_dir, mut store, node, created) = pins_in_two_rooms();
    let Selected::Ready(got) = select(&store, &Scope::Room(created.room)).unwrap() else {
        panic!("the purge of a created room was refused");
    };
    carry_out(&mut store, &node, &got.plans, None, &[], &mut OsEntropy).unwrap();

    let found = acts(&store, &node).unwrap();

    let named: Vec<(WriterId, &str)> = found.iter().map(|a| (a.writer, &a.name[..])).collect();
    assert_eq!(named, [(node.device_writer(), ADD), (created.writer, ADD)]);
    let kept = &found[1].content;
    assert_eq!(kept["room"], created.room.to_string());
    assert_eq!(kept.get("text"), None);
}

#[test]
fn the_acts_of_some_rooms_are_those_of_this_node_s_device_seats_there_alone() {
    let (_dir, store, node, created) = pins_in_two_rooms();
    let of = |rooms: &[RoomId]| {
        let rooms = rooms.iter().copied().collect();
        acts_of(&store, &node, &rooms).unwrap()
    };

    assert_eq!(written(&of(&[])), []);
    assert_eq!(
        written(&of(&[created.room])),
        [(created.writer, "room pin")]
    );
    assert_eq!(
        written(&of(&[node.personal_room()])),
        [(node.device_writer(), "personal pin")]
    );
    let elsewhere = RoomId::derive(&[9; 32], &[0; 16]);
    assert_eq!(written(&of(&[elsewhere])), []);
}
