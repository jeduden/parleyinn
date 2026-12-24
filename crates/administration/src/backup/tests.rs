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
