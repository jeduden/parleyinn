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

    let [(seat, content)] = found.as_slice() else {
        panic!("one seat joined: {found:?}");
    };
    assert_eq!(*seat, joined);
    assert_eq!(*content.as_ref().unwrap(), Some(json!({"n": 1})));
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

/// REC-09: a join kept in the payload store is read back like an inline
/// one.
#[test]
fn a_joins_content_is_read_back_from_the_payload_store() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir).with_payload_threshold(1);
    let joined = seat(1, room(1));
    store.add_seat(&joined).unwrap();
    let added = store
        .append(joined.writer, &[event(EventKind::Join, 1)])
        .unwrap();
    let stored = store.event(added[0]).unwrap().unwrap();
    assert!(stored.payload.is_some(), "the join's content is a payload");

    let found = store.joined_seats(None).unwrap();

    let [(_, content)] = found.as_slice() else {
        panic!("one seat joined: {found:?}");
    };
    assert_eq!(*content.as_ref().unwrap(), Some(json!({"n": 1})));
}

/// I6: a run's seat derives from its join, so one that cannot be read
/// back says why, and keeps no other seat from its run.
#[test]
fn a_join_whose_content_does_not_read_back_is_named_with_why() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    for n in [1, 2] {
        store.add_seat(&seat(n, room(1))).unwrap();
        let join = event(EventKind::Join, n.into());
        store.append(writer(n), &[join]).unwrap();
    }
    let unread = "UPDATE events SET content = '{' WHERE writer = ?1";
    store.conn.execute(unread, [writer(1).to_string()]).unwrap();

    let found = store.joined_seats(None).unwrap();

    let content = |n| &found.iter().find(|(s, _)| s.writer == writer(n)).unwrap().1;
    assert_eq!(found.len(), 2);
    assert!(is_corrupt_at(content(1), writer(1), 1), "{found:?}");
    assert_eq!(*content(2).as_ref().unwrap(), Some(json!({"n": 2})));
}

/// Whether `content` says that the event of `writer` at `seq` is corrupt.
fn is_corrupt_at(content: &ReadBack, writer: WriterId, seq: u64) -> bool {
    let at = Address::new(writer, crate::Seq::new(seq).unwrap());

    matches!(content, Err(StoreError::Corrupt { address: Some(a), .. }) if *a == at)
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
    let (nothing, still) = store.recorded_past(from, EventKind::PrincipalAct).unwrap();
    assert_eq!((nothing.len(), still), (0, from));

    store
        .append(writer(1), &[act(2), event(EventKind::TimeMark, 3)])
        .unwrap();
    store.append(writer(2), &[act(4)]).unwrap();
    let (found, next) = store.recorded_past(from, EventKind::PrincipalAct).unwrap();

    assert_eq!(
        read_back(found),
        [
            (at(1, 2), Some(json!({"n": 2}))),
            (at(2, 1), Some(json!({"n": 4}))),
        ]
    );
    let (again, still) = store.recorded_past(next, EventKind::PrincipalAct).unwrap();
    assert_eq!((again.len(), still), (0, next));
    let every = store.recorded_past(RecordedTo::default(), EventKind::PrincipalAct);
    assert_eq!(
        every.unwrap().0.len(),
        3,
        "the default position is before all"
    );
}

#[test]
fn an_event_recorded_after_an_empty_store_s_position_lies_past_it() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let from = store.recorded_to().unwrap();

    store
        .append(writer(1), &[event(EventKind::PrincipalAct, 1)])
        .unwrap();

    let (found, _) = store.recorded_past(from, EventKind::PrincipalAct).unwrap();
    assert_eq!(found.len(), 1);
}

/// The address of the event of writer `n` at `seq`.
fn at(n: u8, seq: u64) -> Address {
    Address::new(writer(n), crate::Seq::new(seq).unwrap())
}

/// `found`, each content read back.
fn read_back(found: Vec<Recorded>) -> Vec<(Address, Option<Value>)> {
    let unwrapped = found
        .into_iter()
        .map(Result::unwrap)
        .map(|(at, content)| (at, content.unwrap()));

    unwrapped.collect()
}

#[test]
fn a_recorded_event_a_purge_erased_has_no_content() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let from = store.recorded_to().unwrap();
    let act = |n| event(EventKind::PrincipalAct, n);
    store.append(writer(1), &[act(1), act(2)]).unwrap();
    let erase = "UPDATE events SET content = NULL WHERE seq = 1";
    store.conn.execute(erase, []).unwrap();

    let (found, _) = store.recorded_past(from, EventKind::PrincipalAct).unwrap();

    let two = Some(json!({"n": 2}));
    assert_eq!(read_back(found), [(at(1, 1), None), (at(1, 2), two)]);
}

/// REC-09: content in the payload store is read back like inline content.
#[test]
fn a_recorded_events_content_is_read_back_from_the_payload_store() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir).with_payload_threshold(1);
    let from = store.recorded_to().unwrap();
    let act = event(EventKind::PrincipalAct, 1);
    let added = store.append(writer(1), &[act]).unwrap();
    let stored = store.event(added[0]).unwrap().unwrap();
    assert!(stored.payload.is_some(), "the act's content is a payload");

    let (found, _) = store.recorded_past(from, EventKind::PrincipalAct).unwrap();

    assert_eq!(read_back(found), [(at(1, 1), Some(json!({"n": 1})))]);
}

/// I6: an event that cannot be read back says why, and keeps none
/// recorded after it from a reader.
#[test]
fn a_recorded_event_whose_content_does_not_read_back_says_why() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let from = store.recorded_to().unwrap();
    let act = |n| event(EventKind::PrincipalAct, n);
    store.append(writer(1), &[act(1), act(2)]).unwrap();
    let damage = "UPDATE events SET content = '{' WHERE seq = 1";
    store.conn.execute(damage, []).unwrap();

    let (found, _) = store.recorded_past(from, EventKind::PrincipalAct).unwrap();

    let [Ok((first, unread)), Ok((second, read))] = found.as_slice() else {
        panic!("two acts were recorded: {found:?}");
    };
    assert_eq!((*first, *second), (at(1, 1), at(1, 2)));
    assert!(is_corrupt_at(unread, writer(1), 1), "{unread:?}");
    assert_eq!(*read.as_ref().unwrap(), Some(json!({"n": 2})));
}

/// I6: an event whose address does not read says so, and keeps none
/// recorded after it from a reader.
#[test]
fn a_recorded_event_whose_address_does_not_read_says_why_and_hides_no_other() {
    for damage in ["writer = 'x'", "seq = 0"] {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir);
        let from = store.recorded_to().unwrap();
        store
            .append(writer(1), &[event(EventKind::PrincipalAct, 1)])
            .unwrap();
        store
            .append(writer(2), &[event(EventKind::PrincipalAct, 2)])
            .unwrap();
        let first = "rowid = (SELECT min(rowid) FROM events)";
        store
            .conn
            .execute(&format!("UPDATE events SET {damage} WHERE {first}"), [])
            .unwrap();

        let (found, next) = store.recorded_past(from, EventKind::PrincipalAct).unwrap();

        let [
            Err(StoreError::Corrupt { address: None, .. }),
            Ok((second, _)),
        ] = found.as_slice()
        else {
            panic!("{damage}: {found:?}");
        };
        assert_eq!(*second, at(2, 1), "{damage}");
        assert_eq!(next, store.recorded_to().unwrap(), "it is read once");
    }
}
