//! The principal's reading of a room this node holds and no run of it
//! has a seat in (VIEW-09), such as the one a backup restore of another
//! node's copy brings (ADM-06): a server built for the principal serves
//! the room a call names, its events enveloped, untrusted and held back
//! as any other's, and every other server refuses it (OQ-45).

use super::recall_calls::{contents, device, tool};
use super::*;
use administration::act::{self, Act, Class};
use administration::quarantine::Selector;
use key::certificate::{SeatCertificate, SeatKind};
use key::key_event::KeyEvent;
use key::recovery_key::RecoveryKey;
use key::signing::{DeviceKey, SeatKey};
use record::commitment::CommitmentKey;
use record::id::Seq;
use store::{NewEvent, StoredSeat};

/// Another node's room as this node holds it: a run seat's three lines,
/// the second with `needle` in it, and a device seat's log, its key's
/// inception and an act.
struct Held {
    room: RoomId,
    run: WriterId,
    device: WriterId,
}

impl Held {
    /// The full address of the run's events `first` to `last`.
    fn address(&self, first: u64, last: u64) -> String {
        format!("parinn:room/{}/w/{}/{first}-{last}", self.room, self.run)
    }
}

/// `f`'s store with another node's room in it.
fn held(f: &Fixture) -> Held {
    let key = DeviceKey::mint(&mut OsEntropy).unwrap();
    let room = RoomId::derive(&[2; 32], &[2; 16]);
    let said = ["one quiet", "two needle", "three quiet"].map(line);
    let recovery = RecoveryKey::mint(&mut OsEntropy).unwrap();
    let minted = KeyEvent::minted(&key, recovery.public()).unwrap();
    let log = [
        NewEvent {
            kind: EventKind::KeyEvent,
            provenance: Provenance::Structural,
            content: minted.to_value(),
            ..line("")
        },
        NewEvent {
            kind: EventKind::PrincipalAct,
            provenance: Provenance::Operator,
            content: json!({"act": "counter_ack"}),
            ..line("")
        },
    ];

    Held {
        room,
        run: seated(f, &key, room, SeatKind::Run, &said),
        device: seated(f, &key, room, SeatKind::Device, &log),
    }
}

/// An unparsed line of a transcript that says `text`.
pub(super) fn line(text: &str) -> NewEvent {
    NewEvent {
        kind: EventKind::UnparsedLine,
        provenance: Provenance::Unparsed,
        content: json!({"line": 1, "text": text}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    }
}

/// The writer of a seat of `kind` certified by `certifying` in `room`,
/// holding `events`.
pub(super) fn seated(
    f: &Fixture,
    certifying: &DeviceKey,
    room: RoomId,
    kind: SeatKind,
    events: &[NewEvent],
) -> WriterId {
    let seat = SeatKey::mint(&mut OsEntropy).unwrap();
    let cert = SeatCertificate::issue(certifying, &seat, room, kind, false).unwrap();
    let record = StoredSeat {
        writer: cert.writer_id(),
        seat: cert.seat_id(),
        room,
        certificate: cert.to_value(),
    };
    let mut store = Store::open(&f.home.store()).unwrap();
    store
        .add_seat_and_append(&record, record.writer, events)
        .unwrap();

    record.writer
}

/// The calls that name the held room, by the argument or by a full
/// address.
fn calls(held: &Held) -> [(&'static str, Value); 6] {
    let room = held.room.to_string();
    let range = format!("{}:1-3", held.run);

    [
        (
            "event_search",
            json!({"query": "needle", "scope": "room", "room": room}),
        ),
        (
            "event_expand",
            json!({"range": range, "scope": "room", "room": room}),
        ),
        (
            "event_expand",
            json!({"range": held.address(1, 3), "scope": "room"}),
        ),
        (
            "event_get",
            json!({"address": held.address(2, 2), "scope": "room"}),
        ),
        ("pin_list", json!({"room": room})),
        ("stat_list", json!({"scope": "room", "room": room})),
    ]
}

#[test]
fn a_server_of_any_held_room_serves_the_one_a_call_names_and_no_other_server_does() {
    let f = fixture();
    let held = held(&f);
    let mut own = f.server();
    let mut any = f.server().with_any_held_room();

    for (name, arguments) in calls(&held) {
        let refused = tool(&mut own, name, arguments.clone());
        let served = tool(&mut any, name, arguments);

        assert_eq!(
            refusal(&refused),
            "this server serves no run yet, so scope \"room\" serves only the personal room",
            "{name}"
        );
        assert_eq!(served["isError"], false, "{name}: {served}");
    }
    assert_eq!(own.take_notes().len(), 6);
    assert!(
        any.take_notes()
            .iter()
            .all(|note| matches!(note, Note::Extended { scope: "room", .. })),
        "none was refused"
    );
}

#[test]
fn a_held_room_is_served_enveloped_and_never_trusted_not_even_its_device_seat_s_acts() {
    let f = fixture();
    let held = held(&f);
    let mut server = f.server().with_any_held_room();
    let room = held.room.to_string();
    let mut served = |name: &str, more: Value| {
        let mut arguments = json!({"scope": "room", "room": room});
        for (key, value) in more.as_object().unwrap() {
            arguments[key] = value.clone();
        }

        envelope_of(&tool(&mut server, name, arguments))
    };

    let lines = served(
        "event_expand",
        json!({"range": format!("{}:1-3", held.run)}),
    );
    let act = served(
        "event_get",
        json!({"address": format!("{}:2", held.device)}),
    );
    let hits = served("event_search", json!({"query": "needle"}));
    let trusted = served(
        "event_search",
        json!({"query": "needle", "trust": "trusted"}),
    );

    assert_eq!(contents(&lines), ["one quiet", "two needle", "three quiet"]);
    assert_eq!(act["items"][0]["provenance"], "operator");
    assert_eq!(hits["items"].as_array().unwrap().len(), 1);
    for envelope in [&lines, &act, &hits] {
        assert!(envelope["warning"].is_string(), "{envelope}");
        for item in envelope["items"].as_array().unwrap() {
            assert_eq!(
                (&item["trust"], &item["origin"], &item["run"]),
                (&json!("untrusted"), &json!("peer"), &json!("other")),
            );
        }
    }
    assert_eq!(trusted["items"], json!([]));
}

#[test]
fn a_quarantine_of_this_node_holds_back_what_a_held_room_holds() {
    let f = fixture();
    let held = held(&f);
    let mut server = f.server().with_any_held_room();
    let mut store = Store::open(&f.home.store()).unwrap();
    let node = Node::find(&f.home, &store).unwrap();
    let add = Act::QuarantineAdd {
        selector: Selector::Room(held.room),
        reason: "suspect".to_owned(),
        class: Class::Cut,
    };
    act::record(&mut store, &node, &add, &mut OsEntropy).unwrap();

    let found = tool(
        &mut server,
        "event_search",
        json!({"query": "needle", "scope": "room", "room": held.room.to_string()}),
    );
    let read = tool(
        &mut server,
        "event_expand",
        json!({"range": held.address(1, 3), "scope": "room"}),
    );

    assert_eq!(envelope_of(&found)["items"], json!([]));
    let envelope = envelope_of(&read);
    assert_eq!(envelope["items"], json!([]));
    assert_eq!(
        envelope["quarantine_markers"],
        json!([{"range": held.address(1, 3)}])
    );
    assert!(!read.to_string().contains("needle"));
}

#[test]
fn a_server_of_any_held_room_refuses_every_other_scope_and_a_room_not_held() {
    let f = fixture();
    let held = held(&f);
    let mut server = f.server().with_any_held_room();
    let [room, personal] = [held.room, f.ingested.room].map(|room| room.to_string());
    let range = format!("{}:1-3", held.run);
    let elsewhere = format!("parinn:room/{personal}/w/{}/1-3", held.run);
    let unheld = RoomId::derive(&[9; 32], &[9; 16]).to_string();

    for (arguments, said) in [
        (json!({"range": range, "room": room}), OUTSIDE_RUN),
        (
            json!({"range": range, "scope": "rooms", "room": room}),
            "scope \"rooms\" needs a run, and this server serves none yet",
        ),
        (
            json!({"range": range, "scope": "room", "room": unheld}),
            "this node holds no such room",
        ),
        (
            json!({"range": range, "scope": "room", "room": personal}),
            "the event lies in another room",
        ),
        (
            json!({"range": format!("{}:1", f.ingested.writer), "scope": "room", "room": room}),
            "the event lies in another room",
        ),
        (
            json!({"range": elsewhere, "scope": "room"}),
            "the event lies in another room",
        ),
    ] {
        let result = tool(&mut server, "event_expand", arguments.clone());

        assert_eq!(refusal(&result), said, "{arguments}");
    }
    assert_eq!(
        server.take_notes(),
        [const { Note::ScopeRefused("event_expand") }; 6]
    );
}

#[test]
fn an_address_alone_names_an_event_of_a_held_room_there_and_on_no_other_server() {
    let f = fixture();
    let held = held(&f);
    let labelled = || f.server().with_labeller(device(&f));
    let (mut own, mut any) = (labelled(), labelled().with_any_held_room());
    // The first label a call names gives every writer one.
    let first = json!({"address": "A1:1", "scope": "room"});
    assert_eq!(tool(&mut own, "event_get", first)["isError"], false);
    let store = Store::open(&f.home.store()).unwrap();
    let label = store.writer_labels(device(&f)).unwrap()[&held.run];
    let [seq, to] = [2, 3].map(|n| Seq::new(n).unwrap());
    let cursor = cursor::Cursor {
        writer: held.run,
        seq,
        offset: 0,
        to,
    };

    for (name, mut arguments) in [
        ("event_expand", json!({"range": format!("{label}·2–3")})),
        ("event_expand", json!({"range": format!("{label}:2-3")})),
        (
            "event_expand",
            json!({"range": format!("{}:2-3", held.run)}),
        ),
        ("event_expand", json!({"cursor": cursor.encode()})),
        ("event_get", json!({"cursor": cursor.encode()})),
    ] {
        arguments["scope"] = json!("room");
        let refused = tool(&mut own, name, arguments.clone());
        let read = tool(&mut any, name, arguments.clone());

        assert_eq!(
            refusal(&refused),
            "the event lies in another room",
            "{arguments}"
        );
        assert_eq!(
            contents(&envelope_of(&read)),
            ["two needle", "three quiet"],
            "{arguments}"
        );
    }
}

#[test]
fn a_server_of_any_held_room_says_what_is_wrong_with_a_writer_only_once_the_scope_is_served() {
    let f = fixture();
    let mut servers = [f.server(), f.server().with_any_held_room()];
    let range = format!("{}:1", WriterId::derive(&[9; 32]));
    let mut said = || {
        servers.each_mut().map(|server| {
            [
                json!({"range": range}),
                json!({"range": range, "scope": "room"}),
            ]
            .map(|arguments| refusal(&tool(server, "event_expand", arguments)))
        })
    };

    let unknown = said();
    f.sql("ALTER TABLE seats RENAME TO moved");
    let unread = said();

    assert_eq!(
        unknown,
        [[OUTSIDE_RUN, "the event's writer has no seat"]; 2]
    );
    assert_eq!(unread, [[OUTSIDE_RUN, UNREADABLE]; 2]);
}
