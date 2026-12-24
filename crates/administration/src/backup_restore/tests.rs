use std::fs;
use std::path::{Path, PathBuf};

use key::random::OsEntropy;
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use serde_json::json;
use store::{NewEvent, StoreError, StoredSeat};
use testkit::TempDir;

use super::*;
use crate::home::Home;
use crate::node::Node;
use crate::node_identity::IdentitySource;

/// A node in a home of its own, with an ingest seat holding three lines.
struct Fixture {
    _dir: TempDir,
    store: Store,
    ingest: StoredSeat,
}

/// A copy of a node's store, as `parinn backup create` writes it.
struct Copy {
    _dir: TempDir,
    path: PathBuf,
    store: Store,
}

/// The home in `dir`, whose machine is `machine`.
fn home(dir: &TempDir, machine: &str) -> Home {
    let identity = dir.path().join("machine-id");
    fs::write(&identity, machine).unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![identity]));
    home.create().unwrap();
    home
}

/// A transcript line holding `text`, of web provenance.
fn line(text: &str) -> NewEvent {
    NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Web,
        content: json!({"text": text}),
        commitment_key: CommitmentKey::from_bytes([7; 32]),
        transcript_timestamp: Some("2026-03-04T05:06:07Z".to_owned()),
    }
}

/// A node started in a home of its own on the machine `machine`.
fn fixture(machine: &str) -> Fixture {
    let dir = TempDir::new().unwrap();
    let home = home(&dir, machine);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let ingest = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    let lines = [1, 2, 3].map(|n| line(&format!("{machine} line {n}")));
    store.append(ingest.writer, &lines).unwrap();

    Fixture {
        _dir: dir,
        store,
        ingest,
    }
}

impl Fixture {
    /// A copy of the store as it stands.
    fn copy(&self) -> Copy {
        let dir = TempDir::new().unwrap();
        self.store
            .copy_to(dir.path(), || Ok::<_, StoreError>(()))
            .unwrap();
        let path = dir.path().join("store.db");

        Copy {
            store: Store::open_read_only(&path).unwrap(),
            path,
            _dir: dir,
        }
    }
}

impl Copy {
    /// The copy with `statement` run in it behind parinn's back.
    fn changed(self, statement: &str) -> Self {
        sql(&self.path, statement);

        self
    }
}

/// Runs `statement` in the store at `path` behind parinn's back.
fn sql(path: &Path, statement: &str) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(statement).unwrap();
}

#[test]
fn a_copy_checks_against_the_key_of_the_node_it_was_taken_of() {
    let b = fixture("b");

    let report = verify_copy(&b.copy().store).unwrap();

    assert_eq!((report.writers, report.events), (2, 7));
}

#[test]
fn a_broken_copy_is_refused_at_its_first_failure() {
    let b = fixture("b");
    let copy = b.copy().changed(&format!(
        "UPDATE events SET content = '{{\"text\":\"other\"}}' WHERE seq = 2 AND writer = '{}'",
        b.ingest.writer
    ));

    let e = verify_copy(&copy.store).unwrap_err();

    assert_eq!(e.class(), "content", "{e}");
}

#[test]
fn a_copy_with_a_schema_object_parinn_does_not_ship_is_refused_before_it_is_read() {
    let b = fixture("b");
    let copy = b.copy().changed(
        "CREATE TRIGGER planted AFTER INSERT ON seats BEGIN DELETE FROM events; END;
         UPDATE events SET content = '{}' WHERE seq = 2",
    );

    let e = verify_copy(&copy.store).unwrap_err();

    assert!(
        matches!(&e, VerifyError::Unshipped { objects } if objects == &["main.planted"]),
        "{e}"
    );
}

#[test]
fn a_copy_whose_device_seat_holds_no_inception_is_refused() {
    let dir = TempDir::new().unwrap();
    let empty = Store::open(&dir.path().join("store.db")).unwrap();

    let e = verify_copy(&empty).unwrap_err();

    assert!(matches!(e, VerifyError::Genesis(_)), "{e}");
    assert_eq!(
        e.to_string(),
        "no device seat of the copy holds the inception of the device key that certified it"
    );
}
