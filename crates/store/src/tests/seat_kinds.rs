//! Telling the seats apart by the kind their certificates name.

use super::*;

/// A seat of `writer(n)` in `room` whose certificate names `kind`.
fn seat_of_kind(n: u8, room: RoomId, kind: &str) -> StoredSeat {
    StoredSeat {
        writer: writer(n),
        seat: SeatId::derive(&room, &[n; 32]),
        room,
        certificate: json!({"seat_kind": kind}),
    }
}

#[test]
fn device_seats_and_run_seat_writers_tell_the_seats_by_their_certificates_kind() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let room = RoomId::derive(&[1; 32], &[2; 16]);
    let elsewhere = RoomId::derive(&[3; 32], &[4; 16]);
    let devices = [
        seat_of_kind(1, room, "device"),
        seat_of_kind(2, elsewhere, "device"),
    ];
    let runs = [seat_of_kind(3, room, "run"), seat_of_kind(4, room, "run")];
    let run_elsewhere = seat_of_kind(5, elsewhere, "run");
    // Its certificate names no seat kind: it is no device seat.
    let unnamed = StoredSeat {
        certificate: json!({}),
        ..seat_of_kind(6, room, "")
    };
    for seat in devices
        .iter()
        .chain(&runs)
        .chain([&run_elsewhere, &unnamed])
    {
        store.add_seat(seat).unwrap();
    }

    let mut want = devices.to_vec();
    want.sort_by_key(|seat| seat.writer);
    assert_eq!(store.device_seats().unwrap(), want);
    let mut want = vec![writer(3), writer(4), writer(6)];
    want.sort();
    assert_eq!(store.run_seat_writers(room).unwrap(), want);
}

#[test]
fn no_run_seat_is_parsed_but_a_certificate_that_hides_its_kind_is_refused() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let room = RoomId::derive(&[1; 32], &[2; 16]);
    let elsewhere = RoomId::derive(&[3; 32], &[4; 16]);
    let device = seat_of_kind(1, room, "device");
    store.add_seat(&device).unwrap();
    store.add_seat(&seat_of_kind(2, room, "run")).unwrap();
    let set = |column: &str, value: &str| {
        let sql = format!("UPDATE seats SET {column} = ?1 WHERE writer = ?2");
        let run = writer(2).to_string();
        store.conn.execute(&sql, [value, &run]).unwrap();
    };

    set("seat", "x");
    assert_eq!(store.device_seats().unwrap(), [device]);

    set("seat", &SeatId::derive(&room, &[2; 32]).to_string());
    set("certificate", "{");
    let refused = |err: StoreError| {
        assert!(
            matches!(&err, StoreError::Corrupt { address: None, what } if what == "seat certificate"),
            "{err}"
        );
    };
    refused(store.device_seats().unwrap_err());
    // Nor does the listing of the run seats leave it out unsaid (I6).
    refused(store.run_seat_writers(room).unwrap_err());
    assert_eq!(store.run_seat_writers(elsewhere).unwrap(), []);
}
