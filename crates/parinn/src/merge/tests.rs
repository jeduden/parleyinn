use std::cell::RefCell;

use administration::home::Home;
use audit::entry::Occurrence;
use record::event::{EventKind, Provenance};
use store::{CommitmentKey, NewEvent, Store, WriterId};

use super::*;
use crate::EXIT_OK;
use crate::tests::{DEV, Process, audited};

fn writer() -> WriterId {
    WriterId::derive(&[7; 32])
}

/// Appends `n` closed segments to `writer()`'s log in `store`.
fn closed_segments(store: &mut Store, n: u8) {
    for i in 1..=n {
        let new = NewEvent {
            kind: EventKind::UnparsedLine,
            provenance: Provenance::Unparsed,
            content: serde_json::json!({"line": i}),
            commitment_key: CommitmentKey::from_bytes([i; 32]),
            transcript_timestamp: None,
        };
        store.append(writer(), &[new]).unwrap();
    }
}

#[test]
fn a_merge_leaves_one_segment_and_audits_nothing() {
    let dir = testkit::TempDir::new().unwrap();
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    closed_segments(&mut store, 3);
    let audited = RefCell::new(0);

    merge(&mut store, "ingest", &|_| *audited.borrow_mut() += 1);

    assert_eq!(store.segments(writer()).unwrap().len(), 1);
    assert_eq!(*audited.borrow(), 0);
}

#[test]
fn a_merge_that_fails_is_counted() {
    let dir = testkit::TempDir::new().unwrap();
    let path = dir.path().join("store.db");
    let mut store = Store::open(&path).unwrap();
    closed_segments(&mut store, 2);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER keep BEFORE DELETE ON segments BEGIN SELECT RAISE(ABORT, 'no'); END",
        )
        .unwrap();
    let counted = RefCell::new(Vec::new());

    merge(&mut store, "mcp", &|o| {
        if let Occurrence::Degraded {
            counter, operation, ..
        } = o
        {
            counted.borrow_mut().push((*counter, *operation));
        }
    });

    assert_eq!(*counted.borrow(), [(Counter::SegmentMergeFailed, "mcp")]);
    assert_eq!(store.segments(writer()).unwrap().len(), 2);
}

#[test]
fn an_ingest_merges_the_closed_segments_it_finds() {
    let p = Process::new();
    let path = p.transcript("a\n");
    assert_eq!(p.invoke(&["ingest", "--path", &path], &DEV).0, EXIT_OK);
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    closed_segments(&mut Store::open(&home.store()).unwrap(), 3);

    assert_eq!(p.invoke(&["ingest", "--path", &path], &DEV).0, EXIT_OK);

    let store = Store::open(&home.store()).unwrap();
    assert_eq!(store.segments(writer()).unwrap().len(), 1);
}

#[test]
fn a_store_that_cannot_open_after_an_ingest_is_counted() {
    let p = Process::new();
    let path = p.transcript("a\n");
    assert_eq!(p.invoke(&["ingest", "--path", &path], &DEV).0, EXIT_OK);
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    std::fs::write(home.store(), "no database").unwrap();

    p.with_context(&DEV, |ctx| after_ingest(ctx, &home));

    assert!(audited(&p).iter().any(|e| {
        e.counter.as_deref() == Some("segment_merge_failed") && e.operation == "ingest"
    }));
}
