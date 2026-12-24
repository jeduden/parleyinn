use key::random::OsEntropy;
use record::commitment::CommitmentKey;
use record::event::Provenance;
use serde_json::json;
use store::NewEvent;
use testkit::TempDir;

use super::*;
use crate::node_identity::IdentitySource;

/// A home of its own in `dir`, on the machine `machine`.
fn home(dir: &TempDir, machine: &str) -> Home {
    std::fs::write(dir.path().join("machine-id"), machine).unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![dir.path().join("machine-id")]));
    home.create().unwrap();

    home
}

/// A home, its open store and its started node.
fn started(machine: &str) -> (TempDir, Home, Store, Node) {
    let dir = TempDir::new().unwrap();
    let home = home(&dir, machine);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();

    (dir, home, store, node)
}

fn remove_device_key(home: &Home) {
    std::fs::remove_file(home.keys().join("device.key")).unwrap();
}

/// Puts the device seat of `node`, and its log, from the store `from` into
/// `store`.
fn reinstate(store: &mut Store, from: &Store, node: &Node) {
    let writer = node.device_writer();
    store
        .add_seat(&from.seat(writer).unwrap().unwrap())
        .unwrap();
    for held in from.log(writer).unwrap() {
        let event = NewEvent {
            kind: held.link.header.kind,
            provenance: held.link.header.provenance.clone(),
            content: held.content.unwrap(),
            commitment_key: CommitmentKey::from_bytes([1; 32]),
            transcript_timestamp: None,
        };
        store.append(writer, &[event]).unwrap();
    }
}

/// Records in `device`'s log that events of `writer` arrived (PRV-13).
fn arrived(store: &mut Store, device: WriterId, writer: WriterId) {
    let event = NewEvent {
        kind: EventKind::Arrival,
        provenance: Provenance::Structural,
        content: json!({"writer": writer.to_string(), "first": 1, "last": 3}),
        commitment_key: CommitmentKey::from_bytes([2; 32]),
        transcript_timestamp: None,
    };
    store.append(device, &[event]).unwrap();
}

/// Why no device seat was told, as text.
fn refused(home: &Home, store: &Store) -> String {
    current_device_writer(home, store).unwrap_err().to_string()
}

const NOT_TOLD: &str = "neither a device key nor the store tells which device seat is the node's";

#[test]
fn a_store_that_holds_no_device_seat_has_no_current_one() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir, "first");
    let store = Store::open(&home.store()).unwrap();

    assert_eq!(current_device_writer(&home, &store).unwrap(), None);
}

/// The node's device seat in a room its principal created holds no
/// inception and no act of the personal room (LANE-35), so it is not the
/// current one.
#[test]
fn the_current_device_seat_is_the_same_with_the_device_key_and_without() {
    let (_dir, home, mut store, node) = started("first");
    node.create_room(&home, &mut store, "the release", &mut OsEntropy)
        .unwrap();
    let current = Some(node.device_writer());
    assert_eq!(current_device_writer(&home, &store).unwrap(), current);

    remove_device_key(&home);

    assert_eq!(current_device_writer(&home, &store).unwrap(), current);
}

/// ADM-06: a device seat has no say once a node identity change left it.
#[test]
fn a_device_seat_a_node_identity_change_replaced_is_not_the_current_one() {
    let (dir, home, mut store, before) = started("first");
    std::fs::write(dir.path().join("machine-id"), "second").unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    assert_ne!(node.device_writer(), before.device_writer());
    let current = Some(node.device_writer());
    assert_eq!(current_device_writer(&home, &store).unwrap(), current);

    remove_device_key(&home);

    assert_eq!(current_device_writer(&home, &store).unwrap(), current);
}

/// I8: a backup restore brings another node's device seats into the store.
#[test]
fn a_device_seat_that_arrived_is_not_the_current_one() {
    let (_dir, home, mut store, node) = started("first");
    let (_other_dir, _, other_store, other) = started("second");
    reinstate(&mut store, &other_store, &other);
    arrived(&mut store, node.device_writer(), other.device_writer());
    remove_device_key(&home);

    let current = Some(node.device_writer());
    assert_eq!(current_device_writer(&home, &store).unwrap(), current);
}

/// I8: another node's log that names this node's device seat as arrived,
/// as a copy it once restored makes it, neither drops that seat nor puts a
/// third node's in its place.
#[test]
fn what_another_node_s_log_says_drops_no_device_seat() {
    let (_dir, home, mut store, node) = started("first");
    let (_other_dir, _, other_store, other) = started("second");
    let (_third_dir, _, third_store, third) = started("third");
    reinstate(&mut store, &other_store, &other);
    reinstate(&mut store, &third_store, &third);
    arrived(&mut store, node.device_writer(), other.device_writer());
    arrived(&mut store, node.device_writer(), third.device_writer());
    arrived(&mut store, other.device_writer(), node.device_writer());
    remove_device_key(&home);

    let current = Some(node.device_writer());
    assert_eq!(current_device_writer(&home, &store).unwrap(), current);
}

/// ADM-06: a device seat a node identity change left keeps what its log
/// says arrived, for the one that replaced it.
#[test]
fn an_arrival_before_a_node_identity_change_still_counts() {
    let (dir, home, mut store, before) = started("first");
    let (_other_dir, _, other_store, other) = started("second");
    reinstate(&mut store, &other_store, &other);
    arrived(&mut store, before.device_writer(), other.device_writer());
    std::fs::write(dir.path().join("machine-id"), "third").unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    remove_device_key(&home);

    let current = Some(node.device_writer());
    assert_eq!(current_device_writer(&home, &store).unwrap(), current);
}

/// A node identity change replaces a device seat of its own room alone.
#[test]
fn a_node_identity_change_in_another_room_replaces_no_device_seat() {
    let seat = |n: u8, room: u8, replaces| Personal {
        writer: WriterId::derive(&[n; 32]),
        room: RoomId::derive(&[room; 32], &[0; 16]),
        key: Digest::of(&[&[n]]),
        replaces,
        arrived: BTreeSet::new(),
    };
    let replacing = Some(Digest::of(&[&[1]]));

    let same = [seat(1, 7, None), seat(2, 7, replacing)];
    assert!(accounts_for_all(&same[1], &same));
    assert!(!accounts_for_all(&same[0], &same));

    let other = [seat(1, 7, None), seat(2, 8, replacing)];
    assert!(!accounts_for_all(&other[1], &other));

    // Two that each claim to replace the other end the walk.
    let loops = [seat(1, 7, Some(Digest::of(&[&[2]]))), seat(2, 7, replacing)];
    assert!(loops.iter().all(|s| accounts_for_all(s, &loops)));
}

/// A run seat's certificate names the device key too, but no device seat.
#[test]
fn a_run_seat_beside_the_device_seat_is_not_the_current_one() {
    let (_dir, home, mut store, node) = started("first");
    node.certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    remove_device_key(&home);

    let current = Some(node.device_writer());
    assert_eq!(current_device_writer(&home, &store).unwrap(), current);
}

/// I6: a key event or a node identity change that does not read may be the
/// one that decides, so it is no seat passed over in silence.
#[test]
fn an_unread_key_event_or_node_identity_change_fails_the_lookup() {
    for kind in [EventKind::KeyEvent, EventKind::NodeIdentityChange] {
        let (_dir, home, mut store, node) = started("first");
        let event = NewEvent {
            kind,
            provenance: Provenance::Structural,
            content: json!({}),
            commitment_key: CommitmentKey::from_bytes([3; 32]),
            transcript_timestamp: None,
        };
        store.append(node.device_writer(), &[event]).unwrap();
        remove_device_key(&home);

        let read = current_device_writer(&home, &store);
        assert!(matches!(read, Err(AdminError::Key(_))), "{read:?}");
    }
}

/// Where the record leaves two device seats, or none, neither is taken for
/// the node's.
#[test]
fn a_record_that_leaves_no_one_device_seat_fails() {
    let (_dir, home, mut store, node) = started("first");
    let (_other_dir, _, other_store, other) = started("second");
    reinstate(&mut store, &other_store, &other);
    remove_device_key(&home);
    assert_eq!(refused(&home, &store), NOT_TOLD);

    // Each of the two nodes restored the other's copy.
    arrived(&mut store, node.device_writer(), other.device_writer());
    arrived(&mut store, other.device_writer(), node.device_writer());
    assert_eq!(refused(&home, &store), NOT_TOLD);
}

/// One whose certificate does not read may be the current one.
#[test]
fn an_unread_certificate_fails_the_lookup_without_the_device_key() {
    let (_dir, home, store, _) = started("first");
    remove_device_key(&home);
    let conn = rusqlite::Connection::open(home.store()).unwrap();
    conn.execute_batch("UPDATE seats SET certificate = '{}'")
        .unwrap();

    let read = current_device_writer(&home, &store);
    assert!(matches!(read, Err(AdminError::Key(_))), "{read:?}");
}

/// A device key that is locked or does not read hides nothing: the record
/// tells the same device seat.
#[test]
fn a_device_key_that_does_not_read_leaves_it_to_the_record() {
    let (_dir, home, store, node) = started("first");
    std::fs::write(home.keys().join("device.key"), "no key").unwrap();

    let current = Some(node.device_writer());
    assert_eq!(current_device_writer(&home, &store).unwrap(), current);
}
