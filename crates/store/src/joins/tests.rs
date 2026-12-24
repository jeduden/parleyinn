use super::*;
use crate::{NewEvent, SeatId, StoredSeat};
use record::commitment::CommitmentKey;
use record::event::Provenance;
use serde_json::json;
use testkit::TempDir;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn room(n: u8) -> RoomId {
    RoomId::derive(&[n; 32], &[0; 16])
}

fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("store.db")).unwrap()
}

fn event(kind: EventKind, n: u64) -> NewEvent {
    NewEvent {
        kind,
        provenance: Provenance::Operator,
        content: json!({"n": n}),
        commitment_key: CommitmentKey::from_bytes([9; 32]),
        transcript_timestamp: None,
    }
}

fn run(n: u8, harness_session: &str, agent_id: Option<&str>) -> IngestedRun {
    IngestedRun {
        writer: writer(n),
        path: format!("/{harness_session}.jsonl"),
        harness_session: harness_session.to_owned(),
        agent_id: agent_id.map(str::to_owned),
    }
}

#[test]
fn the_runs_of_a_harness_session_are_its_own_in_the_order_kept() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let kept = [
        run(3, "s-1", None),
        run(2, "s-2", None),
        run(1, "s-1", Some("explore")),
        run(4, "s-1", None),
    ];
    for run in &kept {
        store.add_run(run).unwrap();
    }

    let found = store.runs_of("s-1").unwrap();

    let [main, _, sub, later] = kept;
    assert_eq!(found, [main, sub, later]);
    assert!(store.runs_of("s-3").unwrap().is_empty());
    assert!(store.runs_of("s-").unwrap().is_empty());
}

fn seat(n: u8, room: RoomId) -> StoredSeat {
    StoredSeat {
        writer: writer(n),
        seat: SeatId::derive(&room, &[n; 32]),
        room,
        certificate: json!({"n": n}),
    }
}

#[test]
fn the_seats_that_joined_are_those_whose_writer_begins_with_a_join() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let (joined, created, late, silent) = (
        seat(1, room(1)),
        seat(2, room(1)),
        seat(3, room(2)),
        seat(4, room(2)),
    );
    for seat in [&joined, &created, &late, &silent] {
        store.add_seat(seat).unwrap();
    }
    let events = [event(EventKind::Join, 1), event(EventKind::CreateRoom, 2)];
    let [join, create] = events;
    store.append(joined.writer, &[join]).unwrap();
    store.append(created.writer, &[create]).unwrap();
    let after = [event(EventKind::TimeMark, 3), event(EventKind::Join, 4)];
    store.append(late.writer, &after).unwrap();

    let found = store.joined_seats(None).unwrap();

    assert_eq!(found, [(joined, Some(json!({"n": 1})))]);
}

#[test]
fn the_seats_that_joined_leave_out_one_rooms_and_come_by_writer_id() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let mut elsewhere = [seat(2, room(2)), seat(3, room(3)), seat(4, room(2))];
    for (n, seat) in std::iter::once(&seat(1, room(1)))
        .chain(&elsewhere)
        .enumerate()
    {
        store.add_seat(seat).unwrap();
        let join = event(EventKind::Join, n as u64);
        store.append(seat.writer, &[join]).unwrap();
    }
    elsewhere.sort_by_key(|s| s.writer);
    let seats = |outside| -> Vec<StoredSeat> {
        let found = store.joined_seats(outside).unwrap();
        found.into_iter().map(|(seat, _)| seat).collect()
    };

    assert_eq!(seats(Some(room(1))), elsewhere);
    assert_eq!(seats(Some(room(9))).len(), 4);
    assert_eq!(seats(None).len(), 4);
}

#[test]
fn a_join_whose_content_does_not_read_is_named_with_none() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    for n in [1, 2] {
        store.add_seat(&seat(n, room(1))).unwrap();
        let join = event(EventKind::Join, n.into());
        store.append(writer(n), &[join]).unwrap();
    }
    let set = |content: Option<&str>, n| {
        let args = (content, writer(n).to_string());
        let update = "UPDATE events SET content = ?1 WHERE writer = ?2";
        store.conn.execute(update, args).unwrap();
    };
    set(None, 1);
    set(Some("{"), 2);

    let found = store.joined_seats(None).unwrap();

    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|(_, content)| content.is_none()));
}

#[test]
fn a_joined_seat_whose_row_does_not_read_is_corrupt() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.add_seat(&seat(1, room(1))).unwrap();
    store
        .append(writer(1), &[event(EventKind::Join, 1)])
        .unwrap();
    store
        .conn
        .execute("UPDATE seats SET seat = 'x'", [])
        .unwrap();

    assert!(matches!(
        store.joined_seats(None),
        Err(StoreError::Corrupt { .. })
    ));
}

#[test]
fn what_was_recorded_past_a_position_is_read_once_whichever_writer_recorded_it() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let act = |n| event(EventKind::PrincipalAct, n);
    store.append(writer(1), &[act(1)]).unwrap();
    let from = store.recorded_to().unwrap();
    let nothing = store.recorded_past(from, EventKind::PrincipalAct).unwrap();
    assert_eq!(nothing, (Vec::new(), from));

    store
        .append(writer(1), &[act(2), event(EventKind::TimeMark, 3)])
        .unwrap();
    store.append(writer(2), &[act(4)]).unwrap();
    let (found, next) = store.recorded_past(from, EventKind::PrincipalAct).unwrap();

    let seq = |n| crate::Seq::new(n).unwrap();
    assert_eq!(
        found,
        [
            (Address::new(writer(1), seq(2)), Some(json!({"n": 2}))),
            (Address::new(writer(2), seq(1)), Some(json!({"n": 4}))),
        ]
    );
    let again = store.recorded_past(next, EventKind::PrincipalAct).unwrap();
    assert_eq!(again, (Vec::new(), next));
    let every = store.recorded_past(RecordedTo::default(), EventKind::PrincipalAct);
    assert_eq!(
        every.unwrap().0.len(),
        3,
        "the default position is before all"
    );
}

#[test]
fn an_empty_store_has_recorded_nothing_past_its_position() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let from = store.recorded_to().unwrap();

    store
        .append(writer(1), &[event(EventKind::PrincipalAct, 1)])
        .unwrap();

    let (found, _) = store.recorded_past(from, EventKind::PrincipalAct).unwrap();
    assert_eq!(found.len(), 1);
}

#[test]
fn a_recorded_event_a_purge_erased_has_no_content_and_one_that_does_not_read_is_left_out() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let from = store.recorded_to().unwrap();
    let act = |n| event(EventKind::PrincipalAct, n);
    store.append(writer(1), &[act(1), act(2), act(3)]).unwrap();
    let set = |update: &str| store.conn.execute(update, []).unwrap();
    set("UPDATE events SET content = NULL WHERE seq = 1");
    set("UPDATE events SET content = '{' WHERE seq = 2");

    let (found, _) = store.recorded_past(from, EventKind::PrincipalAct).unwrap();

    let at = |n| Address::new(writer(1), crate::Seq::new(n).unwrap());
    assert_eq!(found, [(at(1), None), (at(3), Some(json!({"n": 3})))]);
}

#[test]
fn a_recorded_event_whose_address_does_not_read_is_corrupt() {
    for damage in ["writer = 'x'", "seq = 0"] {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir);
        let from = store.recorded_to().unwrap();
        store
            .append(writer(1), &[event(EventKind::PrincipalAct, 1)])
            .unwrap();
        store
            .conn
            .execute(&format!("UPDATE events SET {damage}"), [])
            .unwrap();

        assert!(matches!(
            store.recorded_past(from, EventKind::PrincipalAct),
            Err(StoreError::Corrupt { address: None, .. })
        ));
    }
}
