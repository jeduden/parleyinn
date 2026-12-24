//! Rooms this node creates, each through a new device seat (LANE-35).

use super::*;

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

#[test]
fn a_room_whose_random_source_fails_records_nothing() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let seats = store.seats().unwrap();

    let err = node.create_room(&home, &mut store, "a", &mut Failing);

    assert!(err.is_err());
    assert_eq!(store.seats().unwrap(), seats);
}
