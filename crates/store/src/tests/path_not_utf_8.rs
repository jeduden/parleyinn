//! A home whose path is not UTF-8 holds all its store writes (I8), though
//! `rusqlite` does not give such a path back. Linux alone, as macOS makes
//! no such path.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use super::*;

/// The path of `store.db` in a new home in `dir` whose path is not UTF-8.
fn store_path(dir: &TempDir) -> PathBuf {
    let home = dir.path().join(OsStr::from_bytes(b"home\xff"));
    std::fs::create_dir(&home).unwrap();
    home.join("store.db")
}

#[test]
fn the_search_index_stays_in_the_home() {
    let dir = TempDir::new().unwrap();
    let path = store_path(&dir);
    let mut store = Store::open(&path).unwrap();
    store.append(writer(1), &new_events(2)).unwrap();
    let digest = store.search_index_digest().unwrap();
    drop(store);

    assert!(path.with_file_name(search_index::FILE).exists());
    let read = Store::open_read_only(&path).unwrap();
    assert_eq!(read.search_index_digest().unwrap(), digest);
}

#[test]
fn a_store_given_a_disk_keeps_its_payloads_in_the_home() {
    let dir = TempDir::new().unwrap();
    let path = store_path(&dir);
    let mut store = Store::open(&path).unwrap().with_disk(Box::new(OsDisk));
    let big = sized_event(1, 9000);

    store.append(writer(1), std::slice::from_ref(&big)).unwrap();

    let name = payload::name(&big.commitment_key);
    assert!(path.with_file_name("payloads").join(name).exists());
}
