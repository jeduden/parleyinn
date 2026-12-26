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

/// Removes every key of `home`, as `parinn uninstall --remove all` does.
fn remove_keys(home: &Home) {
    std::fs::remove_dir_all(home.keys()).unwrap();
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

const NOT_TOLD: &str = "neither a device key nor a seat key tells which device seat is the node's";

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

/// I8: only the key of this node's device seat is in its home, so no log
/// another node wrote, and no arrival event left out of this node's, puts
/// another node's device seat in its place: not one that says this node's
/// arrived there, nor one nothing here names.
#[test]
fn another_node_s_device_seat_is_never_the_current_one() {
    for (here, there) in [(false, false), (false, true), (true, false), (true, true)] {
        let (_dir, home, mut store, node) = started("first");
        let (_other_dir, _, other_store, other) = started("second");
        reinstate(&mut store, &other_store, &other);
        if here {
            arrived(&mut store, node.device_writer(), other.device_writer());
        }
        if there {
            arrived(&mut store, other.device_writer(), node.device_writer());
        }
        remove_device_key(&home);

        let current = Some(node.device_writer());
        let read = current_device_writer(&home, &store).unwrap();
        assert_eq!(read, current, "{here} {there}");
    }
}

/// Once every key is gone, the only device seat is still the node's, but
/// beside another node's nothing tells which one is.
#[test]
fn without_any_key_only_a_sole_device_seat_is_the_current_one() {
    let (_dir, home, mut store, node) = started("first");
    remove_keys(&home);
    let current = Some(node.device_writer());
    assert_eq!(current_device_writer(&home, &store).unwrap(), current);

    let (_other_dir, _, other_store, other) = started("second");
    reinstate(&mut store, &other_store, &other);
    arrived(&mut store, other.device_writer(), node.device_writer());
    assert_eq!(refused(&home, &store), NOT_TOLD);
}

/// ADM-06: once every key is gone, nothing tells the device seat a node
/// identity change left from the one it moved to.
#[test]
fn without_any_key_a_node_identity_change_leaves_no_current_device_seat() {
    let (dir, home, mut store, _) = started("first");
    std::fs::write(dir.path().join("machine-id"), "second").unwrap();
    Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    remove_keys(&home);

    assert_eq!(refused(&home, &store), NOT_TOLD);
}

/// A seat key that does not read may be the current device seat's.
#[test]
fn a_seat_key_that_does_not_read_fails_the_lookup() {
    let (_dir, home, store, node) = started("first");
    remove_device_key(&home);
    let entry = format!("seat-{}.key", node.device_seat());
    std::fs::write(home.keys().join(entry), "no key").unwrap();

    let read = current_device_writer(&home, &store);
    assert!(matches!(read, Err(AdminError::Key(_))), "{read:?}");
}

/// Personal device seat `n` of a home that holds its key, in room `room`.
fn held(n: u8, room: u8, replaces: Option<u8>) -> Personal {
    Personal {
        writer: WriterId::derive(&[n; 32]),
        room: RoomId::derive(&[room; 32], &[0; 16]),
        key: Digest::of(&[&[n]]),
        held: true,
        replaces: replaces.map(|r| Digest::of(&[&[r]])),
        arrived: BTreeSet::new(),
    }
}

/// ADM-06: a node identity change leaves a device seat of its own room
/// alone, whether or not the seat it moved to is still held.
#[test]
fn a_node_identity_change_leaves_only_a_seat_of_its_room() {
    let second = Some(WriterId::derive(&[2; 32]));
    assert_eq!(current(&[held(1, 7, None), held(2, 7, Some(1))]), second);
    assert_eq!(current(&[held(1, 7, None), held(2, 8, Some(1))]), None);

    let mut lost = held(2, 7, Some(1));
    lost.held = false;
    assert_eq!(current(&[held(1, 7, None), lost]), None);
}

/// The seat of a clone of this home, whose node identity change names this
/// node's device key, replaces nothing here once its log arrived.
#[test]
fn a_clone_s_node_identity_change_that_arrived_leaves_no_seat_here() {
    let mut clone = held(2, 7, Some(1));
    clone.held = false;
    let mut own = held(1, 7, None);
    own.arrived.insert(clone.writer.to_string());

    let writer = Some(own.writer);
    assert_eq!(current(&[own, clone]), writer);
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

/// PRV-13: whose log arrived decides which node identity change counts.
#[test]
fn an_arrival_event_that_names_no_writer_fails_the_lookup() {
    let (_dir, home, mut store, node) = started("first");
    let event = NewEvent {
        kind: EventKind::Arrival,
        provenance: Provenance::Structural,
        content: json!({"first": 1, "last": 3}),
        commitment_key: CommitmentKey::from_bytes([3; 32]),
        transcript_timestamp: None,
    };
    store.append(node.device_writer(), &[event]).unwrap();
    remove_device_key(&home);

    let why = refused(&home, &store);
    assert!(why.contains("an arrival event names no writer"), "{why}");
}

/// I6: a store that fails is said, never read as a home without a seat.
#[test]
fn a_store_whose_seats_or_events_do_not_read_fails_the_lookup() {
    for table in ["seats", "events"] {
        let (_dir, home, store, _) = started("first");
        remove_device_key(&home);
        let conn = rusqlite::Connection::open(home.store()).unwrap();
        conn.execute_batch(&format!("ALTER TABLE {table} RENAME TO gone"))
            .unwrap();

        let read = current_device_writer(&home, &store);
        assert!(
            matches!(read, Err(AdminError::Store(_))),
            "{table}: {read:?}"
        );
    }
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

/// A device key that does not read hides nothing: the seat key tells the
/// same device seat.
#[test]
fn a_device_key_that_does_not_read_leaves_it_to_the_seat_key() {
    let (_dir, home, store, node) = started("first");
    std::fs::write(home.keys().join("device.key"), "no key").unwrap();

    let current = Some(node.device_writer());
    assert_eq!(current_device_writer(&home, &store).unwrap(), current);
}
