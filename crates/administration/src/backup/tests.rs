use std::fs;

use key::random::OsEntropy;
use testkit::TempDir;

use super::*;
use crate::node::Node;

fn home(dir: &TempDir) -> Home {
    let root = dir.path().join(".parinn");
    let home = Home::locate(Some(root.as_os_str()), None).unwrap();
    home.create().unwrap();
    home
}

/// A started node's store, copied into a new directory, and the node's
/// public device key.
fn copied(dir: &TempDir) -> (Home, PathBuf, PublicKey) {
    let home = home(dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let dest = destination(&home, &dir.path().join("copy")).unwrap();
    store
        .copy_to(&dest, || Ok::<(), store::StoreError>(()))
        .unwrap();

    (home, dest, node.device().public())
}

#[cfg(unix)]
#[test]
fn a_destination_is_a_new_directory_only_its_owner_reads() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let home = home(&dir);

    let made = destination(&home, &dir.path().join("copy")).unwrap();

    assert_eq!(made, fs::canonicalize(dir.path().join("copy")).unwrap());
    let mode = fs::metadata(made).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn a_destination_that_exists_is_refused_and_left() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let taken = dir.path().join("taken");
    fs::write(&taken, "mine").unwrap();

    let e = destination(&home, &taken).unwrap_err();

    assert!(matches!(e, DestinationError::Taken(_)), "{e}");
    assert!(
        e.to_string()
            .ends_with("exists already: name a new directory")
    );
    assert!(std::error::Error::source(&e).is_none());
    assert_eq!(fs::read_to_string(taken).unwrap(), "mine");
}

#[test]
fn a_destination_inside_the_home_is_refused_and_not_left_behind() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let inside = home.root().join("copy");

    let e = destination(&home, &inside).unwrap_err();

    assert!(matches!(e, DestinationError::InsideHome(_)), "{e}");
    assert!(e.to_string().ends_with("lies inside the home"));
    assert!(!inside.exists());
}

#[test]
fn a_destination_whose_parent_is_missing_cannot_be_made() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);

    let e = destination(&home, &dir.path().join("no/copy")).unwrap_err();

    assert!(matches!(e, DestinationError::Io { .. }), "{e}");
    assert!(std::error::Error::source(&e).is_some());
    assert!(e.to_string().contains("no/copy: "), "{e}");
}

#[test]
fn a_destination_with_no_home_to_compare_with_is_not_left_behind() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("no-home");
    let home = Home::locate(Some(missing.as_os_str()), None).unwrap();

    let e = destination(&home, &dir.path().join("copy")).unwrap_err();

    assert!(matches!(e, DestinationError::Io { .. }), "{e}");
    assert!(!dir.path().join("copy").exists());
}

#[test]
fn a_copy_of_a_record_passes_verify() {
    let dir = TempDir::new().unwrap();
    let (_, dest, node_key) = copied(&dir);

    let report = check(&dest, &node_key).unwrap();

    assert_eq!(report.writers, 1);
    assert!(report.events > 0);
}

#[test]
fn a_copy_changed_after_it_was_made_fails_verify() {
    let dir = TempDir::new().unwrap();
    let (_, dest, node_key) = copied(&dir);
    let db = rusqlite::Connection::open(dest.join("store.db")).unwrap();
    db.execute("UPDATE events SET content = '{}' WHERE seq = 1", [])
        .unwrap();
    drop(db);

    let e = check(&dest, &node_key).unwrap_err();

    assert_eq!(e.class(), "content", "{e}");
}

#[test]
fn a_directory_with_no_copy_in_it_cannot_be_checked() {
    let dir = TempDir::new().unwrap();
    let (_, _, node_key) = copied(&dir);

    let e = check(&dir.path().join("nothing"), &node_key).unwrap_err();

    assert_eq!(e.class(), "store", "{e}");
}
