use std::fs;

use super::*;
use crate::home::Home;
use crate::node::Node;
use crate::node_identity::IdentitySource;
use key::random::OsEntropy;
use key::signing::SeatKey;
use record::commitment::CommitmentKey;
use record::event::Provenance;
use record::id::RoomId;
use serde_json::json;
use store::NewEvent;
use testkit::TempDir;

fn home(dir: &TempDir) -> Home {
    fs::write(dir.path().join("machine-id"), "first\n").unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![dir.path().join("machine-id")]));
    home.create().unwrap();
    home
}

fn origin(store: &Store, node: &Node, writer: WriterId) -> Origin {
    derive(store, &node.device().public()).unwrap()[&writer]
}

#[test]
fn the_device_seat_and_a_run_seat_a_key_of_this_node_certified_are_witnessed() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let run = node
        .certify_run_seat(&mut store, &key, &mut OsEntropy)
        .unwrap();

    assert_eq!(
        origin(&store, &node, node.device_writer()),
        Origin::Witnessed
    );
    assert_eq!(origin(&store, &node, run.writer), Origin::Witnessed);
}

#[test]
fn an_ingest_seat_reads_ingested() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let ingest = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();

    assert_eq!(origin(&store, &node, ingest.writer), Origin::Ingested);
}

#[test]
fn a_seat_whose_certificate_record_the_device_seat_lacks_reads_peer() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let cert = SeatCertificate::issue(
        node.device(),
        &key,
        node.personal_room(),
        SeatKind::Run,
        false,
    )
    .unwrap();
    let seat = StoredSeat {
        writer: cert.writer_id(),
        seat: cert.seat_id(),
        room: cert.room,
        certificate: cert.to_value(),
    };
    store.add_seat(&seat).unwrap();

    assert_eq!(origin(&store, &node, seat.writer), Origin::Peer);
}

#[test]
fn a_seat_another_key_certified_reads_peer() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let other = key::signing::DeviceKey::mint(&mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let cert =
        SeatCertificate::issue(&other, &key, node.personal_room(), SeatKind::Run, false).unwrap();
    let seat = StoredSeat {
        writer: cert.writer_id(),
        seat: cert.seat_id(),
        room: cert.room,
        certificate: cert.to_value(),
    };
    store.add_seat(&seat).unwrap();

    assert_eq!(origin(&store, &node, seat.writer), Origin::Peer);
}

#[test]
fn a_seat_whose_certificate_does_not_read_or_names_another_writer_reads_peer() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let mut seat = store.seat(node.device_writer()).unwrap().unwrap();
    let keys = KeySet::load(&store, &node.device().public()).unwrap();
    assert_eq!(keys.origin_of(&seat), Origin::Witnessed);
    assert_eq!(keys.device_writer(), Some(node.device_writer()));

    seat.room = RoomId::derive(&[9; 32], &[9; 16]);
    assert_eq!(keys.origin_of(&seat), Origin::Peer);
    seat.certificate = serde_json::json!({"unrelated": true});
    assert_eq!(keys.origin_of(&seat), Origin::Peer);
}

#[test]
fn after_a_node_identity_change_no_writer_reads_witnessed_or_ingested() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let old = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let ingest = old
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    fs::write(dir.path().join("machine-id"), "second\n").unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let run = node
        .certify_run_seat(&mut store, &key, &mut OsEntropy)
        .unwrap();

    let origins = derive(&store, &node.device().public()).unwrap();

    let keys = KeySet::load(&store, &node.device().public()).unwrap();
    assert_eq!(
        keys.device_writer(),
        None,
        "no key of this node's is its own"
    );
    assert_eq!(origins.len(), 4);
    assert!(origins.values().all(|o| *o == Origin::Peer));
    assert_eq!(origins[&old.device_writer()], Origin::Peer);
    assert_eq!(origins[&ingest.writer], Origin::Peer);
    assert_eq!(origins[&run.writer], Origin::Peer);
}

/// Records in `room` a device seat of a key of its own whose log begins
/// with a node identity change event naming `replaces` as the key it
/// replaced, then its `minted`; the key.
fn change_naming(store: &mut Store, room: RoomId, replaces: &PublicKey) -> PublicKey {
    let device = key::signing::DeviceKey::mint(&mut OsEntropy).unwrap();
    let recovery = key::recovery_key::RecoveryKey::mint(&mut OsEntropy).unwrap();
    let seat = SeatKey::mint(&mut OsEntropy).unwrap();
    let cert = SeatCertificate::issue(&device, &seat, room, SeatKind::Device, false).unwrap();
    let change = NodeIdentityChange {
        replaces: replaces.fingerprint(),
        key: device.public().fingerprint(),
        chain_head: record::chain::SeenHead::new(
            Address::new(cert.writer_id(), Seq::FIRST),
            record::digest::RecordDigest::ZERO,
        ),
    };
    let minted = key::key_event::KeyEvent::minted(&device, recovery.public()).unwrap();
    let event = |kind, content| store::NewEvent {
        kind,
        provenance: record::event::Provenance::Structural,
        content,
        commitment_key: store::CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    let seat = StoredSeat {
        writer: cert.writer_id(),
        seat: cert.seat_id(),
        room: cert.room,
        certificate: cert.to_value(),
    };
    let log = [
        event(EventKind::NodeIdentityChange, change.to_value()),
        event(EventKind::KeyEvent, minted.to_value()),
    ];
    store.add_seat_and_append(&seat, seat.writer, &log).unwrap();

    device.public()
}

#[test]
fn a_node_identity_change_replaces_this_node_s_key_in_its_personal_room_alone() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let ingest = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    let key = node.device().public();
    let own = |store: &Store| {
        let origins = derive(store, &key).unwrap();
        (origins[&node.device_writer()], origins[&ingest.writer])
    };

    // What a device seat in another room says of the key replaces nothing.
    change_naming(&mut store, RoomId::derive(&[9; 32], &[9; 16]), &key);

    assert_eq!(own(&store), (Origin::Witnessed, Origin::Ingested));
    let keys = DeviceKeys::load(&store, &key).unwrap();
    assert_eq!(keys.device_writer(), Some(node.device_writer()));
    assert!(keys.certified(&ingest));
    assert!(keys.device_writers().eq([node.device_writer()]));

    change_naming(&mut store, node.personal_room(), &key);

    assert_eq!(own(&store), (Origin::Peer, Origin::Peer));
}

#[test]
fn the_device_keys_reach_each_replaced_key_while_origin_reads_peer() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let mut seats = Vec::new();
    let mut nodes = Vec::new();
    for machine in ["first", "second", "third"] {
        fs::write(dir.path().join("machine-id"), format!("{machine}\n")).unwrap();
        let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
        let ingest = node
            .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
            .unwrap();
        seats.push(ingest);
        nodes.push(node);
    }
    let [first, second, third] = [&nodes[0], &nodes[1], &nodes[2]];

    let keys = DeviceKeys::load(&store, &third.device().public()).unwrap();

    assert_eq!(keys.device_writer(), Some(third.device_writer()));
    let devices = [third, second, first].map(Node::device_writer);
    assert_eq!(keys.device_writers().collect::<Vec<_>>(), devices);
    assert!(keys.certified(&seats[2]) && !keys.certified_by_replaced_key(&seats[2]));
    for seat in &seats[..2] {
        assert!(!keys.certified(seat) && keys.certified_by_replaced_key(seat));
    }
    assert!(
        derive(&store, &third.device().public())
            .unwrap()
            .values()
            .all(|o| *o == Origin::Peer)
    );
}

#[test]
fn the_device_keys_of_other_nodes_are_those_with_a_device_seat_outside_the_personal_room() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let replaced = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    fs::write(dir.path().join("machine-id"), "second\n").unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let key = node.device().public();
    let personal = node.personal_room();
    let elsewhere = RoomId::derive(&[9; 32], &[9; 16]);

    change_naming(&mut store, personal, &replaced.device().public());
    let none = device_keys_of_other_nodes(&store, &key).unwrap();
    let other = change_naming(&mut store, elsewhere, &key);
    // A device seat whose log does not begin with its key's inception.
    let unstarted = key::signing::DeviceKey::mint(&mut OsEntropy).unwrap();
    let seat = SeatKey::mint(&mut OsEntropy).unwrap();
    let cert =
        SeatCertificate::issue(&unstarted, &seat, elsewhere, SeatKind::Device, false).unwrap();
    store
        .add_seat(&StoredSeat {
            writer: cert.writer_id(),
            seat: cert.seat_id(),
            room: cert.room,
            certificate: cert.to_value(),
        })
        .unwrap();
    let one = device_keys_of_other_nodes(&store, &key).unwrap();
    let unknown = device_keys_of_other_nodes(&store, &unstarted.public()).unwrap();

    assert_eq!(none, BTreeSet::new(), "a node clone shares the room");
    assert_eq!(one, BTreeSet::from([other.fingerprint()]));
    assert_eq!(
        unknown,
        BTreeSet::new(),
        "no room is another's while the key's own device seat is not found"
    );
}

#[test]
fn another_nodes_key_captured_nothing_here() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let ingest = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    let other = key::signing::DeviceKey::mint(&mut OsEntropy).unwrap();

    let seat = SeatKey::mint(&mut OsEntropy).unwrap();
    let cert = SeatCertificate::issue(&other, &seat, node.personal_room(), SeatKind::Device, false)
        .unwrap();
    store
        .add_seat(&StoredSeat {
            writer: cert.writer_id(),
            seat: cert.seat_id(),
            room: cert.room,
            certificate: cert.to_value(),
        })
        .unwrap();

    let keys = DeviceKeys::load(&store, &other.public()).unwrap();
    assert_eq!(
        keys.device_writer(),
        None,
        "a device seat whose log holds no inception is no device key's"
    );

    assert_eq!(keys.device_writer(), None);
    assert_eq!(keys.device_writers().next(), None);
    assert!(!keys.certified(&ingest) && !keys.certified_by_replaced_key(&ingest));
}

#[test]
fn the_origins_names_are_fixed() {
    assert_eq!(
        [
            Origin::Witnessed,
            Origin::Ingested,
            Origin::Bundle,
            Origin::Peer
        ]
        .map(Origin::as_str),
        ["witnessed", "ingested", "bundle", "peer"]
    );
}

#[test]
fn a_second_genesis_log_in_the_store_is_no_key_of_this_node() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    // Another node's whole genesis, as a later plan may store it.
    let other_dir = TempDir::new().unwrap();
    let other_home =
        crate::home::Home::locate(Some(other_dir.path().join(".parinn").as_os_str()), None)
            .unwrap();
    other_home.create().unwrap();
    let mut other_store = Store::open(&other_home.store()).unwrap();
    let other = Node::open(&other_home, &mut other_store, &mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let foreign = other
        .certify_run_seat(&mut other_store, &key, &mut OsEntropy)
        .unwrap();
    for seat in other_store.seats().unwrap() {
        store.add_seat(&seat).unwrap();
        for stored in other_store.log(seat.writer).unwrap() {
            let event = store::NewEvent {
                kind: stored.link.header.kind,
                provenance: stored.link.header.provenance.clone(),
                content: stored.content.clone().unwrap(),
                commitment_key: stored.commitment_key.clone().unwrap(),
                transcript_timestamp: None,
            };
            store.append(seat.writer, &[event]).unwrap();
        }
    }

    let keys = KeySet::load(&store, &node.device().public()).unwrap();
    let foreign_seat = store.seat(foreign.writer).unwrap().unwrap();

    assert_eq!(keys.origin_of(&foreign_seat), Origin::Peer);
}

#[test]
fn a_device_seat_is_told_from_a_run_seat_by_its_certificate() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let run = node
        .certify_run_seat(&mut store, &key, &mut OsEntropy)
        .unwrap();

    assert!(is_device_seat(
        &store.seat(node.device_writer()).unwrap().unwrap()
    ));
    assert!(!is_device_seat(&run));
}

#[test]
fn a_forged_device_seat_is_no_device_key_s() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let mut certificate = store
        .seat(node.device_writer())
        .unwrap()
        .unwrap()
        .certificate;
    certificate["room"] = serde_json::json!(RoomId::derive(&[9; 32], &[9; 16]).to_string());
    let forged = SeatCertificate::from_value(&certificate).unwrap();
    assert!(forged.check().is_err(), "its signature no longer holds");
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute(
            "UPDATE seats SET certificate = ?1 WHERE writer = ?2",
            [certificate.to_string(), node.device_writer().to_string()],
        )
        .unwrap();

    let keys = DeviceKeys::load(&store, &node.device().public()).unwrap();

    assert_eq!(keys.device_writer(), None);
}

/// Appends to the device seat of `node` a run end that does not read, so
/// whoever reads more of it than it needs fails.
fn spoil(home: &Home, store: &mut Store, node: &Node) {
    let run_end = NewEvent {
        kind: EventKind::RunEnd,
        provenance: Provenance::Structural,
        content: json!({}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    store.append(node.device_writer(), &[run_end]).unwrap();
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute("UPDATE events SET content = 'x' WHERE kind = 'run_end'", [])
        .unwrap();
    assert!(store.log(node.device_writer()).is_err());
}

#[test]
fn the_device_keys_read_of_each_device_seat_only_its_certificate_records() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let started = |store: &mut Store| {
        let node = Node::open(&home, store, &mut OsEntropy).unwrap();
        let ingest = node
            .certify_ingest_seat(&home, store, &mut OsEntropy)
            .unwrap();
        (node, ingest)
    };

    let (first, replaced) = started(&mut store);
    fs::write(dir.path().join("machine-id"), "second\n").unwrap();
    let (second, ingest) = started(&mut store);
    spoil(&home, &mut store, &first);
    spoil(&home, &mut store, &second);

    let keys = DeviceKeys::load(&store, &second.device().public()).unwrap();
    assert!(keys.certified(&ingest));
    assert!(keys.certified_by_replaced_key(&replaced));
}

#[test]
fn the_key_set_reads_of_the_device_seat_only_its_certificate_records() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let ingest = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    spoil(&home, &mut store, &node);

    assert_eq!(origin(&store, &node, ingest.writer), Origin::Ingested);
}

#[test]
fn a_certificate_record_that_does_not_read_fails_each_read_of_the_device_keys() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    node.certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute(
            "UPDATE events SET content = 'x' WHERE kind = 'certificate_record'",
            [],
        )
        .unwrap();

    let key = node.device().public();
    let device_keys = DeviceKeys::load(&store, &key).err();
    let origins = derive(&store, &key).err();

    for failed in [device_keys, origins] {
        assert!(
            matches!(failed, Some(StoreError::Corrupt { .. })),
            "{failed:?}"
        );
    }
}

#[test]
fn a_seat_that_only_claims_the_device_seat_kind_hides_neither_the_node_nor_its_key() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let room = node.personal_room();
    let mut cert = SeatCertificate::issue(node.device(), &key, room, SeatKind::Run, false).unwrap();
    // Signed as a run seat's, so naming it a device seat voids it.
    cert.seat_kind = SeatKind::Device;
    let void = StoredSeat {
        writer: cert.writer_id(),
        seat: cert.seat_id(),
        room,
        certificate: cert.to_value(),
    };
    // Its certificate holds nothing else, and the lowest writer id has it
    // read before the node's own device seat.
    let unread = StoredSeat {
        writer: WriterId::parse(&"0".repeat(64)).unwrap(),
        seat: record::id::SeatId::derive(&room, &[0; 32]),
        room,
        certificate: serde_json::json!({"seat_kind": "device"}),
    };
    store.add_seat(&void).unwrap();
    store.add_seat(&unread).unwrap();
    assert_eq!(store.device_seats().unwrap().len(), 3);

    let keys = KeySet::load(&store, &node.device().public()).unwrap();
    let found = Node::find(&home, &store).unwrap();

    assert_eq!(keys.device_writer(), Some(node.device_writer()));
    assert_eq!(found.device_writer(), node.device_writer());
}
