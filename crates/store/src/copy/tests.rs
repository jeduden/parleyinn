use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use record::commitment::{CommitmentKey, commit};
use record::event::{EventKind, Provenance};
use record::id::{Seq, WriterId};
use serde_json::json;
use testkit::TempDir;

use super::*;
use crate::payload::Disk;
use crate::{Erase, NewEvent};

fn writer() -> WriterId {
    WriterId::derive(&[1; 32])
}

/// An event under the commitment key of the byte `key`, which names its
/// payload.
fn event(text: &str, key: u8) -> NewEvent {
    NewEvent {
        kind: EventKind::UnparsedLine,
        provenance: Provenance::Unparsed,
        content: json!({ "text": text }),
        commitment_key: CommitmentKey::from_bytes([key; 32]),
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
    let events = [event("small", 1), event(&"long ".repeat(40), 2)];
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

/// A disk on which other processes do `then` once, as soon as it has
/// read a first payload.
struct Interrupted<F>(Mutex<Option<F>>);

impl<F: FnOnce() + Send> Interrupted<F> {
    fn by(then: F) -> Box<Self> {
        Box::new(Self(Mutex::new(Some(then))))
    }
}

impl<F: FnOnce() + Send> Disk for Interrupted<F> {
    fn write_synced(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        OsDisk.write_synced(path, bytes)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        OsDisk.rename(from, to)
    }

    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        OsDisk.sync_dir(dir)
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        let bytes = OsDisk.read(path);
        if let Some(then) = self.0.lock().unwrap().take() {
            then();
        }

        bytes
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        OsDisk.remove(path)
    }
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

/// The bytes of every file below `dir`, read as text.
fn texts_in(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(texts_in(&path));
        } else {
            let bytes = fs::read(&path).unwrap();
            out.push((path, String::from_utf8_lossy(&bytes).into_owned()));
        }
    }

    out
}

/// PRV-08: a prompt commitment's key stays on this node, outside every
/// backup. Enough of them to fill pages of their own.
#[test]
fn a_copy_holds_no_prompt_commitment_and_no_key_of_one() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    store.conn.execute_batch("BEGIN").unwrap();
    let held: Vec<(String, String)> = (0..300_u16)
        .map(|n| {
            let mut bytes = [7; 32];
            bytes[..2].copy_from_slice(&n.to_be_bytes());
            let key = CommitmentKey::from_bytes(bytes);
            let commitment = commit(&key, &json!("continue")).unwrap().to_string();
            let row = params![n.to_string(), key.to_hex(), commitment];
            store
                .conn
                .execute(
                    "INSERT INTO prompt_commitments VALUES ('s', ?1, ?2, ?3, 0)",
                    row,
                )
                .unwrap();
            (key.to_hex(), commitment)
        })
        .collect();
    store.conn.execute_batch("COMMIT").unwrap();

    store.copy_to(&dest, meanwhile).unwrap();

    for (file, text) in texts_in(&dest) {
        for (key, commitment) in &held {
            assert!(!text.contains(key), "a key in {}", file.display());
            assert!(!text.contains(commitment), "one in {}", file.display());
        }
    }
    let copy = Store::open_read_only(&dest.join("store.db")).unwrap();
    assert_eq!(copy.prompt_commitment("s", "0").unwrap(), None);
    assert!(copy.foreign_schema_objects().unwrap().is_empty());
    assert!(store.prompt_commitment("s", "0").unwrap().is_some());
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

/// Leaves a purge pending in the store at `path`.
fn pend_purge(path: &Path) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(crate::purge::SCHEMA).unwrap();
    conn.execute_batch("INSERT INTO purge_journal (kind, target) VALUES ('payload', 'x')")
        .unwrap();
}

#[test]
fn a_store_with_a_pending_purge_is_not_copied() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    pend_purge(&dir.path().join("store.db"));

    let e = store.copy_to(&dest, meanwhile).unwrap_err();

    assert!(matches!(e, StoreError::PurgePending), "{e}");
    assert_eq!(
        e.to_string(),
        "a purge is pending: run parinn rebuild to finish it"
    );
    assert!(fs::read_dir(&dest).unwrap().next().is_none());
}

#[test]
fn other_processes_write_and_purge_while_payloads_are_copied() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    let path = dir.path().join("store.db");
    let store = store.with_disk(Interrupted::by(move || {
        let mut other = Store::open(&path).unwrap().with_payload_threshold(64);
        let later = [event(&"later ".repeat(40), 3)];
        other.append(writer(), &later).unwrap();
        let second = Seq::new(2).unwrap();
        let erased = Erase {
            writer: writer(),
            first: second,
            last: second,
        };
        let purged = other.purge(writer(), &[], &[erased]).unwrap();
        assert!(purged.finished.vacuumed);
    }));

    store.copy_to(&dest, meanwhile).unwrap();

    let copy = Store::open_read_only(&dest.join("store.db")).unwrap();
    assert_eq!(copy.log(writer()).unwrap(), store.log(writer()).unwrap());
    assert_eq!(copy.log(writer()).unwrap().len(), 3);
    let later = crate::payload::name(&CommitmentKey::from_bytes([3; 32]));
    assert_eq!(payloads_in(&dest), [later]);
}

#[test]
fn a_purge_left_pending_while_payloads_are_copied_fails_the_copy() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    let path = dir.path().join("store.db");
    let store = store.with_disk(Interrupted::by(move || pend_purge(&path)));

    let e = store.copy_to(&dest, meanwhile).unwrap_err();

    assert!(matches!(e, StoreError::PurgePending), "{e}");
    assert!(!dest.join("store.db").exists());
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

/// Another process's connection to the store in `dir`, which waits for
/// no lock.
fn other_process(dir: &TempDir) -> Connection {
    let other = Connection::open(dir.path().join("store.db")).unwrap();
    other.busy_timeout(Duration::ZERO).unwrap();
    other
}

#[test]
fn other_processes_wait_while_the_caller_takes_what_goes_with_the_store() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);
    let other = other_process(&dir);

    let e = store
        .copy_to(&dest, || -> Result<(), StoreError> {
            assert!(other.execute_batch("BEGIN IMMEDIATE").is_err());
            Err(StoreError::PurgePending)
        })
        .unwrap_err();

    assert!(matches!(e, StoreError::PurgePending), "{e}");
    other.execute_batch("BEGIN IMMEDIATE; ROLLBACK").unwrap();
}

#[test]
fn a_copy_gives_back_what_the_caller_took_and_lets_other_processes_write() {
    let dir = TempDir::new().unwrap();
    let (store, dest) = filled(&dir);

    let taken = store.copy_to(&dest, || Ok::<_, StoreError>("taken"));

    assert_eq!(taken.unwrap(), "taken");
    let other = other_process(&dir);
    other.execute_batch("BEGIN IMMEDIATE; ROLLBACK").unwrap();
}

/// SQLite gives no path of a database that is not in a file, nor one
/// that is not UTF-8.
#[test]
fn a_store_whose_path_sqlite_does_not_give_is_not_locked() {
    let dir = TempDir::new().unwrap();
    drop(filled(&dir));
    let unnamed = Connection::open_in_memory().unwrap();
    let store = Store::over(unnamed, &dir.path().join("store.db")).unwrap();

    let e = store.write_lock().unwrap_err();

    assert_eq!(
        e.to_string(),
        "the store file: the store's path is not text"
    );
}

#[test]
fn the_payloads_named_are_those_of_events_that_keep_one() {
    let dir = TempDir::new().unwrap();
    let (mut store, _) = filled(&dir);
    let kept = crate::payload::name(&CommitmentKey::from_bytes([2; 32]));
    assert_eq!(named(&store.conn).unwrap(), [kept].into());
    let purged = Erase {
        writer: writer(),
        first: Seq::new(2).unwrap(),
        last: Seq::new(2).unwrap(),
    };

    store.purge(writer(), &[], &[purged]).unwrap();

    assert_eq!(named(&store.conn).unwrap(), BTreeSet::new());
}
