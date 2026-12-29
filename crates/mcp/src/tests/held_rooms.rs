//! The principal's reading of a room this node holds and no run of it
//! has a seat in (VIEW-09), such as the one a backup restore of another
//! node's copy brings (ADM-06): a server built for the principal serves
//! the room a call names, its events enveloped, untrusted and held back
//! as any other's, and every other server refuses it (OQ-45).

use super::recall_calls::{contents, device, tool};
use super::unread_calls::unread_by;
use super::*;
use administration::act::{self, Act, Class};
use administration::node_identity::IdentitySource;
use administration::purge::{self, Planned, Reason, Tombstone};
use administration::quarantine::Selector;
use key::certificate::{SeatCertificate, SeatKind};
use key::key_event::KeyEvent;
use key::recovery_key::RecoveryKey;
use key::signing::{DeviceKey, SeatKey};
use record::commitment::CommitmentKey;
use record::digest::RecordDigest;
use record::id::Seq;
use store::{Erase, NewEvent, StoredSeat};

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
        seen: Vec::new(),
    };
    act::record(&mut store, &node, &add, &[], &mut OsEntropy).unwrap();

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
            .map(|arguments| {
                let said = refusal(&tool(server, "event_expand", arguments));
                (said, server.take_notes())
            })
        })
    };
    let outside = || {
        let notes = vec![Note::ScopeRefused("event_expand")];
        (OUTSIDE_RUN.to_owned(), notes)
    };

    let unknown = said();
    f.sql("ALTER TABLE seats RENAME TO moved");
    let unread = said();

    for [run, room] in unknown {
        assert_eq!(run, outside());
        assert_eq!(room.0, "the event's writer has no seat");
        assert!(!room.1.iter().any(Note::is_failure), "{:?}", room.1);
    }
    for [run, (said, notes)] in unread {
        assert_eq!(run, outside());
        let [Note::Unread { tool, what, cause }] = notes.as_slice() else {
            panic!("{said}: {notes:?}");
        };
        assert_eq!((*tool, *what), ("event_expand", Unread::RecordAtAddress));
        assert_eq!(said, what.refusal());
        assert!(cause.contains("no such table"), "{cause}");
    }
}

/// Erases the event at `seq` of `writer` as a retention policy does,
/// its tombstone recorded in the log of `device`.
fn aged_out(f: &Fixture, device: WriterId, writer: WriterId, seq: Seq) {
    let tombstone = Tombstone {
        writer,
        first: seq,
        last: seq,
        count: 1,
        reason: "retention".to_owned(),
        policy: Some("retention.max_age".to_owned()),
        commitments: RecordDigest::ZERO,
        acts: Vec::new(),
    };
    let recorded = NewEvent {
        kind: EventKind::Tombstone,
        provenance: Provenance::Structural,
        content: tombstone.to_value(),
        ..line("")
    };
    let range = Erase {
        writer,
        first: seq,
        last: seq,
    };
    let mut store = Store::open(&f.home.store()).unwrap();
    store.purge(device, &[recorded], &[range]).unwrap();
}

/// How the refusal of an event whose content is a loss ends.
const LOST: &str = "was removed, and no tombstone explains it: run parinn verify";

#[test]
fn a_held_room_shows_the_tombstones_its_own_node_recorded_there_and_those_of_this_node() {
    let f = fixture();
    let held = held(&f);
    let [first, last] = [1, 3].map(|n| Seq::new(n).unwrap());
    let mut server = f.server().with_any_held_room();
    let range = json!({"range": held.address(1, 3), "scope": "room"});

    aged_out(&f, held.device, held.run, first);
    let of_its_node = tool(&mut server, "event_expand", range.clone());
    let mut store = Store::open(&f.home.store()).unwrap();
    let node = Node::find(&f.home, &store).unwrap();
    let planned = purge::plan(&store, held.run, last, last, &Reason::Purged).unwrap();
    let Planned::Ready(plan) = planned else {
        panic!("refused");
    };
    purge::carry_out(&mut store, &node, &[*plan], None, &[], &mut OsEntropy).unwrap();
    let of_both = tool(&mut server, "event_expand", range);

    let its_own = json!({"range": held.address(1, 1), "reason": "retention"});
    let here = json!({"range": held.address(3, 3), "reason": "purged"});
    let envelope = envelope_of(&of_its_node);
    assert_eq!(contents(&envelope), ["two needle", "three quiet"]);
    assert_eq!(envelope["tombstones"], json!([its_own]));
    let envelope = envelope_of(&of_both);
    assert_eq!(contents(&envelope), ["two needle"]);
    assert_eq!(envelope["tombstones"], json!([its_own, here]));
}

#[test]
fn a_held_room_shows_a_tombstone_another_node_recorded_in_a_room_of_its_own() {
    let f = fixture();
    let held = held(&f);
    let key = DeviceKey::mint(&mut OsEntropy).unwrap();
    let room = RoomId::derive(&[3; 32], &[3; 16]);
    let device = seated(&f, &key, room, SeatKind::Device, &[line("")]);
    aged_out(&f, device, held.run, Seq::FIRST);
    let mut server = f.server().with_any_held_room();

    let read = tool(
        &mut server,
        "event_expand",
        json!({"range": held.address(1, 3), "scope": "room"}),
    );

    let envelope = envelope_of(&read);
    assert_eq!(contents(&envelope), ["two needle", "three quiet"]);
    assert_eq!(
        envelope["tombstones"],
        json!([{"range": held.address(1, 1), "reason": "retention"}])
    );
}

#[test]
fn a_read_of_events_no_purge_erased_reads_no_tombstone() {
    let f = fixture();
    let held = held(&f);
    aged_out(&f, held.device, held.run, Seq::FIRST);
    f.sql("UPDATE events SET content = 'not json' WHERE kind = 'tombstone'");
    let mut server = f.server().with_any_held_room();
    let mut read = |first| {
        let range = json!({"range": held.address(first, 3), "scope": "room"});
        tool(&mut server, "event_expand", range)
    };

    let kept = read(2);
    let erased = read(1);

    assert_eq!(contents(&envelope_of(&kept)), ["two needle", "three quiet"]);
    let what = unread_by(&server, "event_expand", &refusal(&erased));
    assert_eq!(what, Unread::RecordAtAddress);
}

#[test]
fn a_tombstone_in_another_node_s_room_explains_no_loss_in_this_node_s_own() {
    let f = fixture();
    let held = held(&f);
    aged_out(&f, held.device, f.ingested.writer, Seq::FIRST);
    let mut server = f.server().with_any_held_room();

    let lost = tool(
        &mut server,
        "event_expand",
        json!({"range": format!("{}:1", f.ingested.writer), "scope": "room"}),
    );

    assert!(refusal(&lost).ends_with(LOST));
}

#[test]
fn another_node_s_tombstone_explains_no_loss_where_no_device_seat_shows_whose_the_writer_is() {
    let f = fixture();
    let held = held(&f);
    let key = DeviceKey::mint(&mut OsEntropy).unwrap();
    let run = seated(&f, &key, held.room, SeatKind::Run, &[line("whose")]);
    aged_out(&f, held.device, run, Seq::FIRST);
    let mut server = f.server().with_any_held_room();

    let lost = tool(
        &mut server,
        "event_expand",
        json!({"range": format!("{run}:1"), "scope": "room"}),
    );

    assert!(refusal(&lost).ends_with(LOST));
}

#[test]
fn another_node_s_tombstone_explains_no_loss_of_what_this_node_recorded_in_a_room_they_share() {
    let f = fixture();
    let held = held(&f);
    let mut store = Store::open(&f.home.store()).unwrap();
    let node = Node::find(&f.home, &store).unwrap();
    let own = seated(&f, node.device(), held.room, SeatKind::Run, &[line("own")]);
    let seat = store.seat(own).unwrap().unwrap();
    let certificate = SeatCertificate::from_value(&seat.certificate).unwrap();
    let record = NewEvent {
        kind: EventKind::CertificateRecord,
        provenance: Provenance::Structural,
        content: json!({"certificate": certificate.digest().to_hex(), "writer": own.to_string()}),
        ..line("")
    };
    store.append(node.device_writer(), &[record]).unwrap();
    let mut server = f.server().with_any_held_room();
    let mut read = || {
        let range = json!({"range": format!("{own}:1"), "scope": "room"});
        tool(&mut server, "event_expand", range)
    };

    let held_here = read();
    aged_out(&f, held.device, own, Seq::FIRST);
    let lost = read();

    let item = &envelope_of(&held_here)["items"][0];
    assert_eq!(item["origin"], "witnessed", "a key of this node's own");
    assert!(refusal(&lost).ends_with(LOST));
}

#[test]
fn another_node_s_tombstone_explains_no_loss_of_this_node_s_after_a_node_identity_change() {
    let f = fixture();
    let held = held(&f);
    let machine_id = f._dir.path().join("machine-id");
    std::fs::write(&machine_id, "another\n").unwrap();
    let changed = f
        .home
        .clone()
        .with_identity(IdentitySource::Files(vec![machine_id]));
    let mut store = Store::open(&f.home.store()).unwrap();
    let node = Node::open(&changed, &mut store, &mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let after = node
        .certify_run_seat(&mut store, &key, &mut OsEntropy)
        .unwrap();
    store.append(after.writer, &[line("own")]).unwrap();
    let mut server = f.server();
    let mut read = |writer: WriterId, seq: Seq| {
        let range = json!({"range": format!("{writer}:{seq}"), "scope": "room"});
        tool(&mut server, "event_expand", range)
    };

    for writer in [f.ingested.writer, after.writer] {
        let held_here = read(writer, Seq::FIRST);
        aged_out(&f, held.device, writer, Seq::FIRST);
        let lost = read(writer, Seq::FIRST);

        assert_eq!(envelope_of(&held_here)["items"][0]["origin"], "peer");
        assert!(refusal(&lost).ends_with(LOST));
    }

    let second = Seq::FIRST.next().unwrap();
    aged_out(&f, node.device_writer(), f.ingested.writer, second);
    let purged = read(f.ingested.writer, second);

    assert_eq!(
        envelope_of(&purged)["tombstones"][0]["reason"],
        "retention",
        "the new key's device seat lies in the same personal room"
    );
}
