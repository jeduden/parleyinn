use super::*;
use crate::{Erase, NewEvent};
use record::event::{EventKind, Provenance};
use record::id::{Seq, WriterId};
use serde_json::json;
use std::path::PathBuf;
use testkit::TempDir;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

/// A transcript line keyed by `n`, above the payload threshold when
/// `long`.
fn line(n: u8, long: bool) -> NewEvent {
    let text = "lorem ".repeat(if long { 100 } else { 1 });
    NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Web,
        content: json!({"text": text}),
        commitment_key: CommitmentKey::from_bytes([n; 32]),
        transcript_timestamp: None,
    }
}

/// A store whose content above 200 bytes goes to the payload store,
/// writer 1 holding one inline event and one payload.
fn filled(dir: &TempDir) -> Store {
    let mut store = Store::open(&dir.path().join("store.db"))
        .unwrap()
        .with_payload_threshold(200);
    let events = [line(1, false), line(2, true)];
    store.append(writer(1), &events).unwrap();
    store
}

/// The payload of the event keyed by `n`.
fn payload(n: u8) -> String {
    crate::payload::name(&CommitmentKey::from_bytes([n; 32]))
}

/// Leaves the file `name` in the payload store, as a crash would.
fn left(dir: &TempDir, name: &str) -> PathBuf {
    let path = dir.path().join("payloads").join(name);
    std::fs::write(&path, "a copy of the purged line").unwrap();
    path
}

#[test]
fn a_purge_removes_each_payload_no_event_names_and_nothing_else() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir);
    let whole = left(&dir, &payload(8));
    let temporary = left(&dir, &format!(".tmp-{}", payload(9)));
    let other = left(&dir, "notes.txt");
    let first = Erase {
        writer: writer(1),
        first: Seq::FIRST,
        last: Seq::FIRST,
    };

    let done = store.purge(writer(2), &[], &[first]).unwrap();

    assert_eq!((done.unnamed, done.finished.payloads), (2, 2));
    assert!(!whole.exists() && !temporary.exists());
    assert!(other.exists(), "no payload, so none of the store's");
    let kept = store.log(writer(1)).unwrap();
    assert!(kept[1].content.is_some(), "a payload an event names stays");
}

#[test]
fn a_payload_whose_append_commits_before_the_purge_does_stays() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir);
    left(&dir, &payload(3));
    left(&dir, &payload(8));
    let unnamed = store.unnamed_payloads().unwrap();
    store.append(writer(1), &[line(3, true)]).unwrap();
    store.conn.execute_batch(super::super::SCHEMA).unwrap();

    assert_eq!(unnamed.journal(&store.conn).unwrap(), 1);

    let journalled = super::super::journalled(&store.conn, PAYLOAD).unwrap();
    let names: Vec<String> = journalled.into_iter().map(|(_, name)| name).collect();
    assert_eq!(names, [payload(8)]);
}

#[test]
fn a_store_that_never_wrote_a_payload_has_none_and_a_directory_it_cannot_list_fails() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(&dir.path().join("store.db")).unwrap();
    assert!(store.unnamed_payloads().unwrap().names.is_empty());
    std::fs::write(dir.path().join("payloads"), "no directory").unwrap();

    let failed = store.unnamed_payloads().err().unwrap();

    assert!(matches!(failed, StoreError::Io(_)), "{failed}");
}

/// The name of a payload is the one its event's commitment key gives
/// (REC-09), so a damaged one neither fails a purge nor gives the payload
/// up (I1).
#[test]
fn a_payload_whose_event_holds_a_damaged_name_stays_and_the_purge_goes_on() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir);
    let damage = "UPDATE events SET payload = CAST(x'ff' AS TEXT) WHERE seq = 2";
    store.conn.execute(damage, []).unwrap();
    let orphan = left(&dir, &payload(8));
    let first = Erase {
        writer: writer(1),
        first: Seq::FIRST,
        last: Seq::FIRST,
    };

    let done = store.purge(writer(2), &[], &[first]).unwrap();

    assert_eq!(done.unnamed, 1);
    assert!(!orphan.exists());
    let whole = dir.path().join("payloads").join(payload(2));
    assert!(whole.exists(), "the event keyed by 2 still names it");
}
