use std::fs;

use key::random::OsEntropy;
use store::StoreError;
use testkit::TempDir;

use super::*;
use crate::verify::verify;

fn home(dir: &TempDir) -> Home {
    let root = dir.path().join(".parinn");
    let home = Home::locate(Some(root.as_os_str()), None).unwrap();
    home.create().unwrap();
    home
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

/// PRV-01: a seat that holds no event is a writer of the copy too, as
/// `parinn verify` counts it. What the home gains after the copy is not.
#[test]
fn a_backup_event_says_how_much_the_copy_holds_and_the_copy_lacks_it() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let ingest = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    let dest = destination(&home, &dir.path().join("copy")).unwrap();
    store.copy_to(&dest, || Ok::<_, StoreError>(())).unwrap();
    let copy = Store::open_read_only(&dest.join("store.db")).unwrap();
    let later = NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Web,
        content: json!({"text": "later"}),
        commitment_key: CommitmentKey::from_bytes([7; 32]),
        transcript_timestamp: None,
    };
    store.append(ingest.writer, &[later]).unwrap();

    let at = record(&mut store, &node, &copy, &mut OsEntropy).unwrap();

    let event = store.event(at).unwrap().unwrap();
    let report = verify(&copy, &node.device().public()).unwrap();
    assert_eq!(at.writer, node.device_writer());
    assert_eq!(event.link.header.kind, EventKind::Backup);
    assert_eq!(event.link.header.provenance, Provenance::Structural);
    assert_eq!(
        event.content.unwrap(),
        json!({"writers": report.writers, "events": report.events})
    );
    assert_eq!(report.writers, 2);
    assert_eq!(copy.event(at).unwrap(), None);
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
fn a_destination_inside_the_home_is_refused_whether_or_not_it_exists() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let inside = home.root().join("copy");

    for dest in [&inside, home.root()] {
        let e = destination(&home, dest).unwrap_err();

        assert!(matches!(e, DestinationError::InsideHome(_)), "{e}");
        assert!(e.to_string().ends_with("lies inside the home"));
    }
    assert!(!inside.exists());
}

#[cfg(unix)]
#[test]
fn a_destination_a_link_leads_into_the_home_is_refused() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(home.root(), &link).unwrap();

    let e = destination(&home, &link.join("copy")).unwrap_err();

    assert!(matches!(e, DestinationError::InsideHome(_)), "{e}");
    assert!(!home.root().join("copy").exists());
}

#[test]
fn a_path_that_names_no_new_directory_exists_already() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);

    // The last is this crate's own, in the directory its tests run in.
    for dest in ["/", "..", "src"] {
        let e = destination(&home, Path::new(dest)).unwrap_err();

        assert!(matches!(e, DestinationError::Taken(_)), "{dest}: {e}");
    }
}

#[test]
fn a_destination_whose_parent_is_missing_or_a_file_cannot_be_made() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    fs::write(dir.path().join("file"), "").unwrap();

    for dest in ["no/copy", "file/copy"] {
        let e = destination(&home, &dir.path().join(dest)).unwrap_err();

        assert!(matches!(e, DestinationError::Io { .. }), "{e}");
        assert!(std::error::Error::source(&e).is_some());
        assert!(e.to_string().contains(&format!("{dest}: ")), "{e}");
    }
}

#[test]
fn a_destination_with_no_home_to_compare_with_is_not_made() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("no-home");
    let home = Home::locate(Some(missing.as_os_str()), None).unwrap();

    let e = destination(&home, &dir.path().join("copy")).unwrap_err();

    assert!(matches!(e, DestinationError::Io { .. }), "{e}");
    assert!(!dir.path().join("copy").exists());
}
