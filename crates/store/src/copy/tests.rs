use std::fs;
use std::path::PathBuf;

use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::WriterId;
use serde_json::json;
use testkit::TempDir;

use super::*;
use crate::NewEvent;

fn writer() -> WriterId {
    WriterId::derive(&[1; 32])
}

fn event(text: &str) -> NewEvent {
    NewEvent {
        kind: EventKind::UnparsedLine,
        provenance: Provenance::Unparsed,
        content: json!({ "text": text }),
        commitment_key: CommitmentKey::from_bytes([7; 32]),
        transcript_timestamp: None,
    }
}

/// Nothing to do while the store is locked.
fn meanwhile() -> Result<(), StoreError> {
    Ok(())
}

/// A store holding a small event and one kept as a payload, and an
/// empty directory to copy it into.
fn filled(dir: &TempDir) -> (Store, PathBuf) {
    let mut store = Store::open(&dir.path().join("store.db"))
        .unwrap()
        .with_payload_threshold(64);
    let events = [event("small"), event(&"long ".repeat(40))];
    store.append(writer(), &events).unwrap();
    let dest = dir.path().join("copy");
    fs::create_dir(&dest).unwrap();

    (store, dest)
}

fn payloads_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir.join("payloads"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_copy_holds_every_event_and_payload_of_the_store() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    fs::write(dir.path().join("payloads/.tmp-orphan"), "cut short").unwrap();

    store.copy_to(&dest, meanwhile).unwrap();

    let copy = Store::open_read_only(&dest.join("store.db")).unwrap();
    assert_eq!(copy.log(writer()).unwrap(), store.log(writer()).unwrap());
    assert_eq!(
        copy.segments(writer()).unwrap(),
        store.segments(writer()).unwrap()
    );
    assert!(copy.search_index_is_derived(&|| true).unwrap());
    assert_eq!(payloads_in(&dest).len(), 1);
    assert!(dest.join(search_index::FILE).exists());
}

#[cfg(unix)]
#[test]
fn every_file_of_a_copy_is_readable_only_by_its_owner() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);

    store.copy_to(&dest, meanwhile).unwrap();

    let payload = dest.join("payloads").join(&payloads_in(&dest)[0]);
    for file in [
        dest.join("store.db"),
        dest.join(search_index::FILE),
        payload,
    ] {
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{}", file.display());
    }
}

#[test]
fn a_payload_missing_from_the_store_is_missing_from_the_copy() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    fs::remove_dir_all(dir.path().join("payloads")).unwrap();

    store.copy_to(&dest, meanwhile).unwrap();

    assert!(!dest.join("payloads").exists());
}

#[test]
fn a_payload_that_cannot_be_read_fails_the_copy() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    let name = payloads_in(dir.path())[0].clone();
    let path = dir.path().join("payloads").join(name);
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();

    let e = store.copy_to(&dest, meanwhile).unwrap_err();

    assert!(matches!(e, StoreError::Io(_)), "{e}");
}

#[test]
fn a_store_with_a_pending_purge_is_not_copied() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    store.conn.execute_batch(crate::purge::SCHEMA).unwrap();
    store
        .conn
        .execute(
            "INSERT INTO purge_journal (kind, target) VALUES ('payload', 'x')",
            [],
        )
        .unwrap();

    let e = store.copy_to(&dest, meanwhile).unwrap_err();

    assert!(matches!(e, StoreError::PurgePending), "{e}");
    assert_eq!(
        e.to_string(),
        "a purge is pending: run parinn rebuild to finish it"
    );
    assert!(fs::read_dir(&dest).unwrap().next().is_none());
}

#[test]
fn a_copy_over_an_earlier_one_is_refused() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    store.copy_to(&dest, meanwhile).unwrap();

    let e = store.copy_to(&dest, meanwhile).unwrap_err();

    assert!(matches!(e, StoreError::Sqlite(_)), "{e}");
}

#[test]
fn a_store_opened_with_no_search_index_is_copied_without_one() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    drop(store);
    fs::remove_file(dir.path().join(search_index::FILE)).unwrap();
    let store = Store::open_read_only(&dir.path().join("store.db")).unwrap();

    store.copy_to(&dest, meanwhile).unwrap();

    assert!(dest.join("store.db").exists());
    assert!(!dest.join(search_index::FILE).exists());
}

#[test]
fn writers_wait_while_the_caller_copies_what_goes_with_the_store() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    let other = rusqlite::Connection::open(dir.path().join("store.db")).unwrap();

    let e = store
        .copy_to(&dest, || {
            assert!(other.execute_batch("BEGIN IMMEDIATE").is_err());
            Err(StoreError::PurgePending)
        })
        .unwrap_err();

    assert!(matches!(e, StoreError::PurgePending), "{e}");
    other.execute_batch("BEGIN IMMEDIATE; ROLLBACK").unwrap();
}
