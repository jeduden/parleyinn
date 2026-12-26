use testkit::TempDir;

use super::*;

#[cfg(unix)]
#[test]
fn a_new_store_file_is_created_readable_only_by_its_owner_before_sqlite_opens_it() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("store.db");

    create_owner_only(&path).unwrap();
    create_owner_only(&path).unwrap();

    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(matches!(
        create_owner_only(&dir.path().join("no/such/dir/store.db")),
        Err(StoreError::Io(_))
    ));
}

#[cfg(unix)]
#[test]
fn a_store_file_others_can_read_is_refused_and_left_as_it_is() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("store.db");
    create_owner_only(&path).unwrap();
    assert!(owner_only(&path).is_ok());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();

    let refused = owner_only(&path).unwrap_err();

    assert!(
        matches!(refused, StoreError::Permissions { mode: 0o640 }),
        "{refused}"
    );
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
    assert!(matches!(
        owner_only(&dir.path().join("no.db")),
        Err(StoreError::Io(_))
    ));
}
