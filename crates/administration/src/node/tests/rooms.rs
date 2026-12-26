//! Rooms this node creates, each through a new device seat (LANE-35).

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::*;
use crate::tests::Draws;

#[test]
fn a_created_room_s_first_act_is_its_device_seat_s_and_its_id_derives_from_the_seat_key() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let before = store.log(node.device_writer()).unwrap().len();

    let seat = node
        .create_room(&home, &mut store, "release", &mut OsEntropy)
        .unwrap();

    assert_ne!(seat.room, node.personal_room());
    let log = store.log(seat.writer).unwrap();
    assert_eq!(kinds(&log), [(EventKind::CreateRoom, Provenance::Operator)]);
    let act = log[0].content.clone().unwrap();
    assert_eq!(act["room"], json!(seat.room.to_string()));
    assert_eq!(act["title"], json!("release"));
    let cert = SeatCertificate::from_value(&seat.certificate).unwrap();
    assert_eq!(
        (cert.seat_kind, cert.ingest_seat, cert.room),
        (SeatKind::Device, false, seat.room)
    );
    let nonce = record::digest::unhex(act["nonce"].as_str().unwrap()).unwrap();
    assert_eq!(seat.room, RoomId::derive(cert.seat_key.as_bytes(), &nonce));
    let kept = SeatKey::fetch(&files(&home), &Entry::seat(cert.seat_id())).unwrap();
    assert_eq!(kept.public(), cert.seat_key);
    let device = store.log(node.device_writer()).unwrap();
    assert_eq!(device.len(), before + 1);
    let record = device[before].content.clone().unwrap();
    assert_eq!(record["writer"], json!(seat.writer.to_string()));
    let report = crate::verify::verify(&store, &node.device().public()).unwrap();
    assert_eq!(report.void_create_room_acts, []);
}

#[test]
fn each_room_created_has_its_own_seat_nonce_and_id() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();

    let first = node
        .create_room(&home, &mut store, "a", &mut OsEntropy)
        .unwrap();
    let second = node
        .create_room(&home, &mut store, "a", &mut OsEntropy)
        .unwrap();

    assert_ne!(first.room, second.room);
    assert_ne!(first.writer, second.writer);
    // A later start still finds the personal room, not a created one.
    let again = Node::find(&home, &store).unwrap();
    assert_eq!(again.personal_room(), node.personal_room());
}

#[test]
fn the_node_s_device_seat_in_a_room_is_one_its_device_key_certified() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let created = node
        .create_room(&home, &mut store, "a", &mut OsEntropy)
        .unwrap();
    // A run seat, and a device seat another key certified, are not it.
    let ingest = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    let stranger = DeviceKey::mint(&mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let foreign = RoomId::derive(key.public().as_bytes(), &[1; 16]);
    let cert = SeatCertificate::issue(&stranger, &key, foreign, SeatKind::Device, false).unwrap();
    store
        .add_seat_and_append(&seat_record(&cert), cert.writer_id(), &[])
        .unwrap();

    let seats = node.device_seats(&store).unwrap();

    assert_eq!(
        seats,
        [
            (node.personal_room(), node.device_writer()),
            (created.room, created.writer)
        ]
    );
    assert!(seats.iter().all(|(_, w)| *w != ingest.writer));
}

/// The device key certified both seats' keys, but neither certificate
/// proves a device seat in the room its seat is stored in.
#[test]
fn a_seat_its_certificate_does_not_prove_is_none_of_the_node_s_device_seats() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let certify = |kind| {
        let key = SeatKey::mint(&mut OsEntropy).unwrap();
        let room = RoomId::derive(key.public().as_bytes(), &[1; 16]);
        SeatCertificate::issue(node.device(), &key, room, kind, false).unwrap()
    };
    // A run seat's certificate, altered to name a device seat.
    let altered = seat_record(&SeatCertificate {
        seat_kind: SeatKind::Device,
        ..certify(SeatKind::Run)
    });
    // A device seat's certificate, stored in a room it does not name.
    let misplaced = StoredSeat {
        room: RoomId::derive(&[9; 32], &[9; 16]),
        ..seat_record(&certify(SeatKind::Device))
    };
    store.add_seat(&altered).unwrap();
    store.add_seat(&misplaced).unwrap();

    let seats = node.device_seats(&store).unwrap();

    let listed = |seat: &StoredSeat| seats.iter().any(|(_, w)| *w == seat.writer);
    assert!(!listed(&altered), "the altered certificate's seat");
    assert!(!listed(&misplaced), "the seat stored in another room");
}

#[test]
fn a_seat_whose_certificate_does_not_parse_is_passed_over() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let mut create = || {
        node.create_room(&home, &mut store, "a", &mut OsEntropy)
            .unwrap()
    };
    let (kept, unread) = (create(), create());
    let conn = rusqlite::Connection::open(home.store()).unwrap();
    let writer = unread.writer.to_string();
    let changed = conn.execute(
        "UPDATE seats SET certificate = '{}' WHERE writer = ?1",
        [writer],
    );
    assert_eq!(changed.unwrap(), 1);

    let seats = node.device_seats(&store).unwrap();

    let personal = (node.personal_room(), node.device_writer());
    assert_eq!(seats, [personal, (kept.room, kept.writer)]);
}

#[test]
fn the_personal_room_s_seat_comes_first_and_the_others_by_writer_id() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let mut others = [(); 4].map(|()| {
        let seat = node
            .create_room(&home, &mut store, "a", &mut OsEntropy)
            .unwrap();
        (seat.room, seat.writer)
    });
    others.sort_by_key(|(_, writer)| writer.to_string());

    let seats = node.device_seats(&store).unwrap();

    assert_eq!(seats[0], (node.personal_room(), node.device_writer()));
    assert_eq!(seats[1..], others);
}

#[test]
fn a_store_that_cannot_read_its_seats_fails_the_listing_of_device_seats() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let conn = rusqlite::Connection::open(home.store()).unwrap();
    conn.execute("UPDATE seats SET certificate = '{'", [])
        .unwrap();

    let listed = node.device_seats(&store);

    assert!(matches!(listed, Err(AdminError::Store(_))));
}

/// Each file of `home`'s key store, by path, with what it holds.
fn kept_keys(home: &Home) -> BTreeMap<PathBuf, Vec<u8>> {
    fs::read_dir(home.keys())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| (path.clone(), fs::read(path).unwrap()))
        .collect()
}

#[test]
fn a_room_whose_key_the_key_store_does_not_keep_records_nothing() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let held = |store: &Store| {
        let log = store.log(node.device_writer()).unwrap();
        (store.seats().unwrap(), log)
    };
    let before = held(&store);
    // A file where the keys directory was takes no key.
    fs::remove_dir_all(home.keys()).unwrap();
    fs::write(home.keys(), "").unwrap();

    let failed = node.create_room(&home, &mut store, "a", &mut OsEntropy);

    assert!(matches!(failed, Err(AdminError::Key(_))));
    assert_eq!(held(&store), before);
}

#[test]
fn a_room_the_store_does_not_take_records_nothing_and_its_key_names_no_seat() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let held = |store: &Store| {
        let log = store.log(node.device_writer()).unwrap();
        (store.seats().unwrap(), log)
    };
    let (before, keys) = (held(&store), kept_keys(&home).len());
    let conn = rusqlite::Connection::open(home.store()).unwrap();
    // The room's last event: what the transaction wrote before it goes too.
    conn.execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON events WHEN NEW.kind = 'certificate_record' \
         BEGIN SELECT RAISE(ABORT, 'refused by the test'); END;",
    )
    .unwrap();

    let failed = node.create_room(&home, &mut store, "a", &mut OsEntropy);

    assert!(matches!(failed, Err(AdminError::Store(_))));
    assert_eq!(held(&store), before);
    assert_eq!(kept_keys(&home).len(), keys + 1);
}

/// How many draws a room takes: its seat key, its nonce, and the
/// commitment key of each of its two events.
const DRAWS: u32 = 4;

#[test]
fn a_room_whose_random_source_fails_at_any_draw_records_nothing_and_keeps_no_key() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let held = |store: &Store| {
        let log = store.log(node.device_writer()).unwrap();
        (store.seats().unwrap(), log, kept_keys(&home))
    };
    let before = held(&store);

    for draws in 0..DRAWS {
        let failed = node.create_room(&home, &mut store, "a", &mut Draws(draws));

        assert!(matches!(failed, Err(AdminError::Key(_))), "{draws} draws");
        assert_eq!(held(&store), before, "{draws} draws");
    }

    // No draw is left out: one more, and the room is created.
    node.create_room(&home, &mut store, "a", &mut Draws(DRAWS))
        .unwrap();
}

#[test]
fn an_act_of_a_created_room_that_does_not_read_keeps_no_start_from_finding_the_node() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let created = node
        .create_room(&home, &mut store, "a", &mut OsEntropy)
        .unwrap();
    // It sorts before every other writer, so find meets it first.
    let writer = WriterId::parse(&"0".repeat(64)).unwrap();
    let seat = SeatId::derive(&created.room, &[9; 32]);
    let act = |kind| new_event([1; 32], kind, Provenance::Operator, json!({}));
    let acts = [act(EventKind::CreateRoom), act(EventKind::PrincipalAct)];
    store
        .add_seat(&StoredSeat {
            writer,
            seat,
            ..created
        })
        .unwrap();
    store.append(writer, &acts).unwrap();
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute_batch("UPDATE events SET content = '{' WHERE kind = 'principal_act'")
        .unwrap();

    let found = Node::find(&home, &store).unwrap();

    assert_eq!(found.device_writer(), node.device_writer());
    let keys = crate::origin::DeviceKeys::load(&store, &node.device().public()).unwrap();
    assert_eq!(keys.device_writer(), Some(node.device_writer()));
}
