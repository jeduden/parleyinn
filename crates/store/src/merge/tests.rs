use testkit::TempDir;

use record::event::{EventKind, Provenance};
use serde_json::json;

use super::*;
use crate::{CommitmentKey, NewEvent};

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn event(n: u8) -> NewEvent {
    NewEvent {
        kind: EventKind::UnparsedLine,
        provenance: Provenance::Unparsed,
        content: json!({"text": format!("line {n}")}),
        commitment_key: CommitmentKey::from_bytes([n; 32]),
        transcript_timestamp: None,
    }
}

fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("store.db")).unwrap()
}

fn ranges(store: &Store, writer: WriterId) -> Vec<(u64, u64, bool)> {
    store
        .segments(writer)
        .unwrap()
        .iter()
        .map(|s| (s.first.get(), s.last.get(), s.closed))
        .collect()
}

#[test]
fn each_writer_s_adjacent_closed_segments_merge_and_its_log_is_unchanged() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    for n in 1..=3 {
        store.append(writer(1), &[event(n)]).unwrap();
        store.append(writer(2), &[event(n)]).unwrap();
    }
    store.append_open(writer(1), &[event(4)]).unwrap();
    let before = (store.log(writer(1)).unwrap(), store.log(writer(2)).unwrap());

    assert_eq!(store.merge_closed_segments().unwrap(), 4);

    assert_eq!(ranges(&store, writer(1)), [(1, 3, true), (4, 4, false)]);
    assert_eq!(ranges(&store, writer(2)), [(1, 3, true)]);
    assert_eq!(
        (store.log(writer(1)).unwrap(), store.log(writer(2)).unwrap()),
        before
    );
    assert_eq!(store.merge_closed_segments().unwrap(), 0);
}

#[test]
fn segments_apart_stay_apart() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    for n in 1..=4 {
        store.append(writer(1), &[event(n)]).unwrap();
    }
    store
        .conn
        .execute("DELETE FROM segments WHERE first_seq = 2", [])
        .unwrap();

    assert_eq!(store.merge_closed_segments().unwrap(), 1);

    assert_eq!(ranges(&store, writer(1)), [(1, 1, true), (3, 4, true)]);
}

#[test]
fn a_writer_holding_a_segment_of_another_version_is_left_as_it_is() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    for n in 1..=3 {
        store.append(writer(1), &[event(n)]).unwrap();
    }
    store
        .conn
        .execute(
            "UPDATE segments SET format_version = 2 WHERE first_seq = 3",
            [],
        )
        .unwrap();

    assert_eq!(store.merge_closed_segments().unwrap(), 0);

    assert_eq!(ranges(&store, writer(1)).len(), 3);
}

#[test]
fn a_merge_sqlite_refuses_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    for n in 1..=2 {
        store.append(writer(1), &[event(n)]).unwrap();
    }
    store
        .conn
        .execute_batch(
            "CREATE TRIGGER keep BEFORE DELETE ON segments BEGIN SELECT RAISE(ABORT, 'no'); END",
        )
        .unwrap();

    assert!(matches!(
        store.merge_closed_segments(),
        Err(StoreError::Sqlite(_))
    ));
    assert_eq!(ranges(&store, writer(1)), [(1, 1, true), (2, 2, true)]);
}

#[test]
fn a_segment_row_that_does_not_parse_is_corrupt_and_nothing_merges() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    for n in 1..=2 {
        store.append(writer(1), &[event(n)]).unwrap();
    }
    store
        .conn
        .execute("UPDATE segments SET writer = 'x'", [])
        .unwrap();

    assert!(matches!(
        store.merge_closed_segments(),
        Err(StoreError::Corrupt { .. })
    ));
}

#[test]
fn a_run_ends_at_a_gap_and_at_another_writer() {
    let seq = |n| Seq::new(n).unwrap();
    let segment = |w, first, last| Segment {
        writer: writer(w),
        first: seq(first),
        last: seq(last),
        format_version: 1,
        closed: true,
    };
    let run = |w, first, last, segments| Run {
        writer: writer(w),
        first: seq(first),
        last: seq(last),
        segments,
    };

    assert_eq!(
        runs(vec![
            segment(1, 1, 2),
            segment(1, 3, 3),
            segment(1, 5, 6),
            segment(2, 7, 7),
        ]),
        [run(1, 1, 3, 2), run(1, 5, 6, 1), run(2, 7, 7, 1)]
    );
}
