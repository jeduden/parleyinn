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

#[test]
fn the_seats_outside_a_room_are_those_of_every_other() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let seat = |n: u8, room: RoomId| StoredSeat {
        writer: writer(n),
        seat: SeatId::derive(&room, &[n; 32]),
        room,
        certificate: json!({"n": n}),
    };
    let mut elsewhere = [seat(2, room(2)), seat(3, room(3))];
    store.add_seat(&seat(1, room(1))).unwrap();
    for seat in &elsewhere {
        store.add_seat(seat).unwrap();
    }
    elsewhere.sort_by_key(|s| s.writer);

    assert_eq!(store.seats_outside(room(1)).unwrap(), elsewhere);
    assert_eq!(store.seats_outside(room(4)).unwrap().len(), 3);
}

#[test]
fn what_was_recorded_past_a_mark_is_read_once_whichever_writer_recorded_it() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let act = |n| event(EventKind::PrincipalAct, n);
    store.append(writer(1), &[act(1)]).unwrap();
    let mark = store.recorded_to().unwrap();
    let nothing = store.recorded_past(mark, EventKind::PrincipalAct).unwrap();
    assert_eq!(nothing, (Vec::new(), mark));

    store
        .append(writer(1), &[act(2), event(EventKind::TimeMark, 3)])
        .unwrap();
    store.append(writer(2), &[act(4)]).unwrap();
    let (found, next) = store.recorded_past(mark, EventKind::PrincipalAct).unwrap();

    let seq = |n| crate::Seq::new(n).unwrap();
    assert_eq!(
        found,
        [
            (Address::new(writer(1), seq(2)), json!({"n": 2})),
            (Address::new(writer(2), seq(1)), json!({"n": 4})),
        ]
    );
    let again = store.recorded_past(next, EventKind::PrincipalAct).unwrap();
    assert_eq!(again, (Vec::new(), next));
}

#[test]
fn an_empty_store_has_recorded_nothing_past_its_mark() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let mark = store.recorded_to().unwrap();

    store
        .append(writer(1), &[event(EventKind::PrincipalAct, 1)])
        .unwrap();

    let (found, _) = store.recorded_past(mark, EventKind::PrincipalAct).unwrap();
    assert_eq!(found.len(), 1);
}

#[test]
fn a_recorded_event_that_does_not_parse_is_corrupt_and_one_purged_is_left_out() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let mark = store.recorded_to().unwrap();
    let act = |n| event(EventKind::PrincipalAct, n);
    store.append(writer(1), &[act(1), act(2)]).unwrap();
    let past = |store: &Store| store.recorded_past(mark, EventKind::PrincipalAct);
    store
        .conn
        .execute("UPDATE events SET content = NULL WHERE seq = 1", [])
        .unwrap();
    assert_eq!(past(&store).unwrap().0.len(), 1);

    store
        .conn
        .execute("UPDATE events SET content = '{' WHERE seq = 2", [])
        .unwrap();
    assert!(matches!(
        past(&store),
        Err(StoreError::Corrupt { address: Some(a), .. }) if a.seq.get() == 2
    ));

    store
        .conn
        .execute(
            "UPDATE events SET writer = 'x', content = '{}' WHERE seq = 2",
            [],
        )
        .unwrap();
    assert!(matches!(
        past(&store),
        Err(StoreError::Corrupt { address: None, .. })
    ));
}
