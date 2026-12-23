use std::fs;

use testkit::TempDir;

use super::*;

#[test]
fn a_write_replaces_the_file_whole_and_leaves_no_temporary() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a/b/file");
    write(&path, b"\"one\"").unwrap();
    write(&path, b"\"two\"").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"\"two\"");
    assert_eq!(entries(&dir.path().join("a/b")).unwrap(), [path]);
}

#[test]
fn a_temporary_name_another_writer_holds_is_skipped() {
    let dir = TempDir::new().unwrap();
    let pid = std::process::id();
    let held = dir.path().join(format!(".tmp-{pid}-0"));
    fs::write(&held, "theirs").unwrap();
    write(&dir.path().join("file"), b"ours").unwrap();
    assert_eq!(fs::read(&held).unwrap(), b"theirs");
    assert_eq!(fs::read(dir.path().join("file")).unwrap(), b"ours");
}

#[test]
fn a_write_that_cannot_happen_is_an_error() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("plain"), "").unwrap();
    assert!(write(&dir.path().join("plain/file"), b"x").is_err());
    fs::create_dir_all(dir.path().join("taken/inside")).unwrap();
    assert!(write(&dir.path().join("taken"), b"x").is_err());
    assert_eq!(entries(dir.path()).unwrap().len(), 2, "no temporary stays");
}

#[test]
fn a_read_tells_a_missing_entry_from_a_corrupt_one() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("entry");
    assert_eq!(read::<u64>(&path), Read::Missing);
    fs::write(&path, "7").unwrap();
    assert_eq!(read::<u64>(&path), Read::Found(7));
    fs::write(&path, "seven").unwrap();
    assert_eq!(read::<u64>(&path), Read::Corrupt);
    assert_eq!(read::<u64>(dir.path()), Read::Corrupt, "unreadable");
}

#[test]
fn entries_are_sorted_and_leave_temporaries_out() {
    let dir = TempDir::new().unwrap();
    for name in ["b", "a", ".tmp-1-0"] {
        fs::write(dir.path().join(name), "").unwrap();
    }
    let want = [dir.path().join("a"), dir.path().join("b")];
    assert_eq!(entries(dir.path()).unwrap(), want);
    assert_eq!(
        entries(&dir.path().join("none")).unwrap(),
        Vec::<PathBuf>::new()
    );
    assert!(entries(&dir.path().join("a")).is_err());
}

#[test]
fn a_file_already_removed_is_removed() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("file");
    fs::write(&path, "").unwrap();
    remove(&path).unwrap();
    remove(&path).unwrap();
    assert!(remove(dir.path()).is_err());
}

#[test]
fn a_temporary_in_a_folder_that_is_gone_is_an_error() {
    let dir = TempDir::new().unwrap();
    let error = create_temporary(&dir.path().join("none")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}
