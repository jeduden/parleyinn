//! A backup restore that fails part way leaves the store as it was, its
//! payload files included.

use super::*;

/// What a check says it found, in an error of its caller's own.
#[derive(Debug, PartialEq, Eq)]
enum Found {
    Damage,
    Store(String),
}

impl From<StoreError> for Found {
    fn from(e: StoreError) -> Self {
        Self::Store(e.to_string())
    }
}

/// Writer 1 of a copy, whose second and third of four events have
/// payloads, and all of it to take.
fn two_payloads(dir: &TempDir) -> (Store, Reinstated) {
    let copy = copy_with(dir, "copy", &["one", &long("two"), &long("three"), "four"]);
    let taken = Reinstated {
        seats: vec![seat(writer(1), 1)],
        ranges: vec![range(writer(1), 1, 4)],
    };

    (copy, taken)
}

/// An event the device seat records whose content goes to the payload
/// store.
fn long_record(key: u8) -> NewEvent {
    NewEvent {
        content: json!({"ranges": long("range")}),
        ..recorded(key)
    }
}

#[test]
fn a_check_that_fails_rolls_everything_back_with_its_own_error() {
    let dir = TempDir::new().unwrap();
    let (copy, taken) = two_payloads(&dir);
    let mut home = home(&dir);
    let before = whole(&home);
    let mut written = 0;

    let err = home
        .reinstate(&copy, &taken, device(), &[long_record(91)], &[], |store| {
            written = payload_files(store).len();
            Err(Found::Damage)
        })
        .unwrap_err();

    assert_eq!(err.why, Found::Damage);
    assert!(err.left.is_none());
    assert_eq!(written, 3, "the check sees each payload in place");
    assert_eq!(whole(&home), before);
}

#[test]
fn a_store_error_reaches_the_caller_as_its_own() {
    let dir = TempDir::new().unwrap();
    let (copy, _) = two_payloads(&dir);
    let mut home = home(&dir);
    let taken = Reinstated {
        seats: vec![seat(device(), 9)],
        ranges: Vec::new(),
    };
    let before = whole(&home);

    let err = home
        .reinstate(&copy, &taken, device(), &[], &[], |_| Err(Found::Damage))
        .unwrap_err();

    assert_eq!(
        err.why,
        Found::Store("the store: UNIQUE constraint failed: seats.seat".to_owned())
    );
    assert_eq!(whole(&home), before);
}

#[test]
fn an_event_to_record_without_a_canonical_encoding_leaves_nothing() {
    let dir = TempDir::new().unwrap();
    let (copy, taken) = two_payloads(&dir);
    let mut home = home(&dir);
    let before = whole(&home);
    let odd = NewEvent {
        content: json!({"half": 0.5}),
        ..recorded(92)
    };

    let err = home
        .reinstate(&copy, &taken, device(), &[long_record(91), odd], &[], fine)
        .unwrap_err();

    assert!(matches!(err.why, StoreError::Encoding(_)), "{err:?}");
    assert_eq!(whole(&home), before);
}

#[test]
fn a_payload_that_cannot_be_written_leaves_nothing_of_any() {
    for op in ["write", "rename", "sync"] {
        for (nth, key) in [(1, 2), (2, 3), (3, 91)] {
            let dir = TempDir::new().unwrap();
            let (copy, taken) = two_payloads(&dir);
            let mut home = home(&dir).with_disk(Broken::at(op, nth));
            let before = whole(&home);

            let err = home
                .reinstate(&copy, &taken, device(), &[long_record(91)], &[], fine)
                .unwrap_err();

            let failed = if key == 91 {
                Address::new(device(), seq(2))
            } else {
                Address::new(writer(1), seq(key))
            };
            assert_eq!(
                err.why.to_string(),
                format!("the payload of {failed}: no {op}")
            );
            assert_eq!(whole(&home), before, "{op} {nth}");
        }
    }
}

#[test]
fn a_payload_the_copy_lacks_leaves_nothing() {
    let dir = TempDir::new().unwrap();
    let (copy, taken) = two_payloads(&dir);
    let lacking = name(&CommitmentKey::from_bytes([3; 32]));
    fs::remove_file(dir.path().join("copy/payloads").join(lacking)).unwrap();
    let mut home = home(&dir);
    let before = whole(&home);

    let err = home
        .reinstate(&copy, &taken, device(), &[], &[], fine)
        .unwrap_err();

    let third = Address::new(writer(1), seq(3));
    assert!(matches!(err.why, StoreError::Payload { address, .. } if address == third));
    assert_eq!(whole(&home), before);
}

#[test]
fn a_payload_that_cannot_be_removed_is_told_beside_the_error_and_keeps_no_other() {
    let dir = TempDir::new().unwrap();
    let (copy, taken) = two_payloads(&dir);
    let mut home = home(&dir).with_disk(Broken::at("remove", 1));

    let err = home
        .reinstate(&copy, &taken, device(), &[], &[], |_| Err(Found::Damage))
        .unwrap_err();

    assert_eq!(err.why, Found::Damage);
    let left = err.left.unwrap();
    let held: Vec<PathBuf> = payload_files(&home).into_iter().map(|(n, _)| n).collect();
    let named: Vec<PathBuf> = left.payloads.iter().map(PathBuf::from).collect();
    assert_eq!((named.len(), named), (1, held));
    assert_eq!(left.why.to_string(), "the store file: no remove");
    home.reinstate(&copy, &taken, device(), &[], &[], fine)
        .unwrap();
    assert_eq!(payload_files(&home), payload_files(&copy));
}

#[test]
fn payloads_the_store_cannot_be_asked_about_are_told_as_left() {
    let dir = TempDir::new().unwrap();
    let (copy, taken) = two_payloads(&dir);
    let mut home = home(&dir);

    let err = home
        .reinstate(&copy, &taken, device(), &[], &[], |store| {
            // Ends the transaction, so that the rename stays.
            let gone = "ROLLBACK; ALTER TABLE events RENAME TO gone";
            store.conn.execute_batch(gone).unwrap();
            Err(Found::Damage)
        })
        .unwrap_err();

    assert_eq!(err.why, Found::Damage);
    let left = err.left.unwrap();
    assert_eq!(left.payloads.len(), 2);
    assert_eq!(left.why.to_string(), "the store: no such table: events");
}

#[test]
fn a_full_disk_leaves_nothing() {
    let dir = TempDir::new().unwrap();
    let words: Vec<String> = (0..4000).map(|n| format!("word{n}")).collect();
    let copy = copy_with(&dir, "copy", &["one", &words.join(" ")]);
    let mut home = home(&dir);
    let before = whole(&home);
    home.conn
        .execute_batch("PRAGMA idx.max_page_count = 1")
        .unwrap();
    let taken = Reinstated {
        seats: Vec::new(),
        ranges: vec![range(writer(1), 1, 2)],
    };

    let err = home
        .reinstate(&copy, &taken, device(), &[], &[], fine)
        .unwrap_err();

    assert_eq!(err.why.to_string(), "the store: database or disk is full");
    assert_eq!(whole(&home), before);
}

#[test]
fn a_commit_that_fails_leaves_nothing() {
    let dir = TempDir::new().unwrap();
    let (copy, taken) = two_payloads(&dir);
    let mut home = home(&dir);
    home.conn
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE parents (id INTEGER PRIMARY KEY, name TEXT);
             CREATE TABLE children (
                 id INTEGER PRIMARY KEY,
                 parent INTEGER REFERENCES parents DEFERRABLE INITIALLY DEFERRED);",
        )
        .unwrap();
    let before = whole(&home);

    let err = home
        .reinstate(&copy, &taken, device(), &[], &[], |store| {
            // A row SQLite refuses at the commit, and not before.
            let orphan = "INSERT INTO children (parent) VALUES (1)";
            store.conn.execute(orphan, [])?;
            Ok::<_, StoreError>(())
        })
        .unwrap_err();

    assert_eq!(
        err.why.to_string(),
        "the store: FOREIGN KEY constraint failed"
    );
    assert_eq!(whole(&home), before);
}

#[test]
fn a_payload_an_event_names_outlives_a_backup_restore_that_failed() {
    let dir = TempDir::new().unwrap();
    let (copy, taken) = two_payloads(&dir);
    let mut home = home(&dir);
    home.reinstate(&copy, &taken, device(), &[], &[], fine)
        .unwrap();
    let held = payload_files(&home);
    let names = [2, 3].map(|key| name(&CommitmentKey::from_bytes([key; 32])));

    assert!(home.remove_unnamed(&names.into()).is_none());

    assert_eq!(payload_files(&home), held);
}

#[test]
fn a_store_another_process_writes_to_is_busy_and_left_alone() {
    let dir = TempDir::new().unwrap();
    let (copy, taken) = two_payloads(&dir);
    let mut home = home(&dir);
    let other = open(&dir, "home");
    let before = whole(&home);
    home.wait_at_most(std::time::Duration::ZERO).unwrap();
    other.conn.execute_batch("BEGIN IMMEDIATE").unwrap();

    let err = home
        .reinstate(&copy, &taken, device(), &[], &[], fine)
        .unwrap_err();

    assert!(err.why.is_busy(), "{err:?}");
    assert!(err.left.is_none(), "it wrote nothing");
    other.conn.execute_batch("ROLLBACK").unwrap();
    assert_eq!(whole(&home), before);
}
