use std::fs;

use testkit::TempDir;

use super::*;
use crate::Kind;
use crate::testing::list;

fn named(n: usize) -> InputList {
    list(&[(Kind::File, &format!("f{n}"), "1")])
}

fn lists_in(folder: &Path) -> Vec<InputList> {
    read_slots(folder)
        .unwrap()
        .found
        .into_iter()
        .map(|slot| slot.list)
        .collect()
}

#[test]
fn the_list_used_last_comes_first_and_one_set_of_names_is_one_slot() {
    let dir = TempDir::new().unwrap();
    use_list(dir.path(), &named(1)).unwrap();
    use_list(dir.path(), &named(2)).unwrap();
    assert_eq!(lists_in(dir.path()), [named(2), named(1)]);
    let changed = list(&[(Kind::File, "f1", "2")]);
    use_list(dir.path(), &changed).unwrap();
    assert_eq!(lists_in(dir.path()), [changed, named(2)]);
}

#[test]
fn the_ninth_set_of_names_drops_the_least_recently_used() {
    let dir = TempDir::new().unwrap();
    for n in 0..LISTS {
        use_list(dir.path(), &named(n)).unwrap();
    }
    use_list(dir.path(), &named(0)).unwrap();
    use_list(dir.path(), &named(LISTS)).unwrap();
    let lists = lists_in(dir.path());
    assert_eq!(lists.len(), LISTS);
    assert!(lists.contains(&named(0)));
    assert!(!lists.contains(&named(1)));
}

#[test]
fn a_slot_that_is_corrupt_or_misnamed_is_counted_and_not_used() {
    let dir = TempDir::new().unwrap();
    use_list(dir.path(), &named(1)).unwrap();
    let kept = entries(dir.path()).unwrap().remove(0);
    fs::copy(&kept, dir.path().join(Digest::of(b"other").to_string())).unwrap();
    fs::write(dir.path().join("junk"), "{").unwrap();
    let slots = read_slots(dir.path()).unwrap();
    assert_eq!(slots.found.len(), 1);
    assert_eq!(slots.corrupt, 2);
}

fn pass(list: InputList) -> Pass {
    Pass {
        run: "run-1".to_owned(),
        tree: "tree-1".to_owned(),
        input_list: list.digest(),
        facts: list,
    }
}

#[test]
fn every_pass_has_its_own_file_under_its_input_lists_digest() {
    let dir = TempDir::new().unwrap();
    for n in 0..LISTS + 2 {
        write_pass(dir.path(), &pass(named(n))).unwrap();
    }
    assert_eq!(read_passes(dir.path()).unwrap().found.len(), LISTS + 2);
    let want = pass(named(3));
    assert_eq!(read_pass(dir.path(), want.input_list), Read::Found(want));
    assert_eq!(read_pass(dir.path(), Digest::of(b"none")), Read::Missing);
}

#[test]
fn a_pass_that_does_not_match_its_name_or_its_digest_is_corrupt() {
    let dir = TempDir::new().unwrap();
    let mut wrong = pass(named(1));
    wrong.input_list = Digest::of(b"other");
    write_pass(dir.path(), &wrong).unwrap();
    assert_eq!(read_pass(dir.path(), wrong.input_list), Read::Corrupt);
    write_pass(dir.path(), &pass(named(2))).unwrap();
    let under = dir.path().join(Digest::of(b"moved").to_string());
    fs::rename(dir.path().join(named(2).digest().to_string()), under).unwrap();
    assert_eq!(read_pass(dir.path(), Digest::of(b"moved")), Read::Corrupt);
    let passes = read_passes(dir.path()).unwrap();
    assert_eq!((passes.found.len(), passes.corrupt), (0, 2));
}

#[test]
fn a_failure_is_kept_with_its_input_list() {
    let dir = TempDir::new().unwrap();
    for n in 0..LISTS + 2 {
        write_failure(dir.path(), &named(n)).unwrap();
    }
    fs::write(dir.path().join("junk"), "{").unwrap();
    let failures = read_failures(dir.path()).unwrap();
    assert_eq!((failures.found.len(), failures.corrupt), (LISTS + 2, 1));
}

#[test]
fn a_folder_that_cannot_be_used_is_an_error() {
    let dir = TempDir::new().unwrap();
    let plain = dir.path().join("plain");
    fs::write(&plain, "").unwrap();
    assert!(read_slots(&plain).is_err());
    assert!(use_list(&plain, &named(1)).is_err());
    assert!(read_passes(&plain).is_err());
    assert!(write_pass(&plain, &pass(named(1))).is_err());
    assert!(write_failure(&plain, &named(1)).is_err());
    assert!(read_failures(&plain).is_err());
}

/// A link to nothing lists like an entry another process has removed.
#[cfg(unix)]
#[test]
fn an_entry_removed_since_it_was_listed_is_not_corrupt() {
    let dir = TempDir::new().unwrap();
    std::os::unix::fs::symlink(dir.path().join("none"), dir.path().join("gone")).unwrap();
    let failures = read_failures(dir.path()).unwrap();
    assert_eq!((failures.found.len(), failures.corrupt), (0, 0));
}
