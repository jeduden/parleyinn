use std::fs;

use super::*;
use crate::node_identity::IdentitySource;
use key::key_store::{FileKeyStore, KeyStoreKind};
use key::random::OsEntropy;
use testkit::TempDir;

/// A home in `dir`, its node identity read from `dir/machine-id`, with
/// its store and its key store as files.
fn home(dir: &TempDir) -> (Home, Store, FileKeyStore) {
    fs::write(dir.path().join("machine-id"), "first\n").unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![dir.path().join("machine-id")]));
    home.create().unwrap();
    let store = Store::open(&home.store()).unwrap();
    let keys = FileKeyStore::new(home.keys());
    (home, store, keys)
}

/// [`home`], its node started.
fn started(dir: &TempDir) -> (Home, Store, FileKeyStore) {
    let (home, mut store, keys) = home(dir);
    Node::open_in(&home, &keys, &mut store, &mut OsEntropy).unwrap();
    (home, store, keys)
}

/// A key store whose recovery key's entry is locked.
struct Locked(FileKeyStore);

impl KeyStore for Locked {
    fn kind(&self) -> KeyStoreKind {
        self.0.kind()
    }

    fn put(&self, entry: &Entry, secret: &str) -> Result<(), KeyError> {
        self.0.put(entry, secret)
    }

    fn get(&self, entry: &Entry) -> Result<String, KeyError> {
        if *entry == Entry::recovery() {
            return Err(KeyError::Unavailable {
                entry: entry.name().to_owned(),
                reason: "locked".to_owned(),
            });
        }
        self.0.get(entry)
    }

    fn remove(&self, entry: &Entry) -> Result<(), KeyError> {
        self.0.remove(entry)
    }
}

#[test]
fn the_recovery_key_a_start_placed_is_kept_also_after_a_node_identity_change() {
    let dir = TempDir::new().unwrap();
    let (home, mut store, keys) = started(&dir);
    let kept = check_in(&home, &keys, &store).unwrap();
    assert!(matches!(kept, Some(KeptRecoveryKey::Kept)), "{kept:?}");

    fs::write(dir.path().join("machine-id"), "second\n").unwrap();
    let node = Node::open_in(&home, &keys, &mut store, &mut OsEntropy).unwrap();

    assert!(node.identity_change().is_some());
    let kept = check_in(&home, &keys, &store).unwrap();
    assert!(matches!(kept, Some(KeptRecoveryKey::Kept)), "{kept:?}");
}

#[test]
fn an_empty_entry_is_missing() {
    let dir = TempDir::new().unwrap();
    let (home, store, keys) = started(&dir);
    keys.remove(&Entry::recovery()).unwrap();

    let kept = check_in(&home, &keys, &store).unwrap();

    assert!(matches!(kept, Some(KeptRecoveryKey::Missing)), "{kept:?}");
}

#[test]
fn another_recovery_key_and_text_that_spells_none_are_mismatched() {
    let dir = TempDir::new().unwrap();
    let (home, store, keys) = started(&dir);
    keys.remove(&Entry::recovery()).unwrap();
    RecoveryKey::mint(&mut OsEntropy)
        .unwrap()
        .keep(&keys, &Entry::recovery())
        .unwrap();

    let kept = check_in(&home, &keys, &store).unwrap();
    assert!(
        matches!(kept, Some(KeptRecoveryKey::Mismatched)),
        "{kept:?}"
    );

    keys.remove(&Entry::recovery()).unwrap();
    keys.put(&Entry::recovery(), "not a key").unwrap();
    let kept = check_in(&home, &keys, &store).unwrap();
    assert!(
        matches!(kept, Some(KeptRecoveryKey::Mismatched)),
        "{kept:?}"
    );
}

#[test]
fn a_locked_key_store_is_no_missing_key() {
    let dir = TempDir::new().unwrap();
    let (home, store, keys) = started(&dir);

    let kept = check_in(&home, &Locked(keys), &store).unwrap();

    assert!(
        matches!(
            kept,
            Some(KeptRecoveryKey::Unreadable(KeyError::Unavailable { .. }))
        ),
        "{kept:?}"
    );
}

#[test]
fn an_entry_whose_file_cannot_be_read_is_unreadable() {
    let dir = TempDir::new().unwrap();
    let (home, store, keys) = started(&dir);
    keys.remove(&Entry::recovery()).unwrap();
    fs::create_dir(keys.path(&Entry::recovery())).unwrap();

    let kept = check_in(&home, &keys, &store).unwrap();

    assert!(
        matches!(
            kept,
            Some(KeptRecoveryKey::Unreadable(KeyError::File { .. }))
        ),
        "{kept:?}"
    );
}

#[cfg(unix)]
#[test]
fn an_entry_other_os_users_can_read_is_unreadable() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let (home, store, keys) = started(&dir);
    let file = keys.path(&Entry::recovery());
    fs::set_permissions(file, fs::Permissions::from_mode(0o644)).unwrap();

    let kept = check_in(&home, &keys, &store).unwrap();

    assert!(
        matches!(
            kept,
            Some(KeptRecoveryKey::Unreadable(KeyError::Permissions { .. }))
        ),
        "{kept:?}"
    );
}

#[test]
fn a_missing_device_key_fails_the_check() {
    let dir = TempDir::new().unwrap();
    let (home, store, keys) = started(&dir);
    keys.remove(&Entry::device()).unwrap();

    let e = check_in(&home, &keys, &store).unwrap_err();

    assert!(matches!(e, AdminError::Key(e) if e.is_missing()));
}

#[test]
fn nothing_is_checked_before_a_start_finished() {
    let dir = TempDir::new().unwrap();
    let (fresh, store, _) = home(&dir);
    assert!(check(&fresh, &store).unwrap().is_none());

    let dir = TempDir::new().unwrap();
    let (home, store, keys) = started(&dir);
    keys.remove(&Entry::recovery()).unwrap();
    fs::write(home.staged(), "change").unwrap();
    assert!(check_in(&home, &keys, &store).unwrap().is_none());
}

#[test]
fn a_device_seat_without_a_key_event_commits_to_no_digest() {
    let dir = TempDir::new().unwrap();
    let (_, store, keys) = started(&dir);
    let node = Node::find_in(&keys, &store).unwrap();
    let empty_dir = TempDir::new().unwrap();
    let empty = Store::open(&empty_dir.path().join("store.db")).unwrap();

    let e = committed(&node, &empty).unwrap_err();

    assert_eq!(
        e.to_string(),
        "the device seat holds no key event of the device key"
    );
}
