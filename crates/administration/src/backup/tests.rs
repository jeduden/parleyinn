use std::fs;

use testkit::TempDir;

use super::*;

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
