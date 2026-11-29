use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::Duration;

use testkit::TempDir;

use super::{CHUNK, MAX_HASHED, Walk, stat_of};
use crate::Error;
use crate::ignore::{Rules, parse};
use crate::index::{EXECUTABLE, Entry, GITLINK, REGULAR, SYMLINK, Stat};
use crate::sha1::object_id;
use crate::tree_build::{Dir, MAX_DEPTH, nest};

/// An index written long after every file: no entry is racy.
const LATER: (u32, u32) = (u32::MAX, 0);

/// An index written before every file: every entry is racy.
const EARLIER: (u32, u32) = (0, 0);

fn blob(data: &[u8]) -> [u8; 20] {
    object_id("blob", data).to_bytes()
}

fn put(root: &Path, rel: &str, data: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

/// The entry git would stage for `rel` as it is on disk now.
fn staged(root: &Path, rel: &str) -> Entry {
    let path = root.join(rel);
    let meta = fs::symlink_metadata(&path).unwrap();
    let (mode, id) = if meta.is_symlink() {
        let target = fs::read_link(&path).unwrap();
        (SYMLINK, blob(target.to_str().unwrap().as_bytes()))
    } else if meta.permissions().mode() & 0o100 != 0 {
        (EXECUTABLE, blob(&fs::read(&path).unwrap()))
    } else {
        (REGULAR, blob(&fs::read(&path).unwrap()))
    };
    Entry {
        path: rel.as_bytes().to_vec(),
        mode,
        id,
        stat: stat_of(&meta),
    }
}

fn walk_with(
    root: &Path,
    entries: &[Entry],
    written: (u32, u32),
    rules: Rules,
) -> Result<bool, Error> {
    let tracked = nest(entries).unwrap();
    Walk::new(&|| false, written, rules).root(root, &tracked)
}

fn walk(root: &Path, entries: &[Entry], written: (u32, u32)) -> Result<bool, Error> {
    walk_with(root, entries, written, Rules::default())
}

/// A worktree of a file, an executable, a link and a nested file, with
/// its entries.
fn worktree() -> (TempDir, Vec<Entry>) {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    fs::create_dir(root.join(".git")).unwrap();
    put(root, ".git/HEAD", "ignored, never read");
    put(root, "a.txt", "alpha\n");
    put(root, "bin/tool", "#!/bin/sh\n");
    fs::set_permissions(root.join("bin/tool"), fs::Permissions::from_mode(0o755)).unwrap();
    put(root, "src/deep/lib.rs", "fn x() {}\n");
    symlink("a.txt", root.join("link")).unwrap();
    let entries = ["a.txt", "bin/tool", "link", "src/deep/lib.rs"]
        .map(|rel| staged(root, rel))
        .to_vec();
    (dir, entries)
}

fn unsupported(result: Result<bool, Error>) {
    assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
}

#[test]
fn a_worktree_as_staged_matches_by_stat_and_by_hash() {
    let (dir, entries) = worktree();
    assert!(walk(dir.path(), &entries, LATER).unwrap());
    assert!(walk(dir.path(), &entries, EARLIER).unwrap());
}

#[test]
fn a_trusted_stat_is_not_hashed_but_a_racy_one_is() {
    let (dir, mut entries) = worktree();
    entries[0].id = [9; 20];
    assert!(walk(dir.path(), &entries, LATER).unwrap());
    assert!(!walk(dir.path(), &entries, EARLIER).unwrap());
}

#[test]
fn a_change_behind_a_restored_time_is_seen() {
    let (dir, entries) = worktree();
    let path = dir.path().join("a.txt");
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    let ctime = || stat_of(&fs::metadata(&path).unwrap()).ctime;
    let before = ctime();
    // A coarse clock can leave the change time where it was: write until
    // it moves, as any later write would.
    for _ in 0..400 {
        fs::write(&path, "ALPHA\n").unwrap();
        if ctime() != before {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_ne!(ctime(), before, "the change time never moved");
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
}

#[test]
fn a_missing_or_retyped_tracked_path_differs() {
    let (dir, entries) = worktree();
    fs::remove_file(dir.path().join("a.txt")).unwrap();
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
    fs::create_dir(dir.path().join("a.txt")).unwrap();
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
    let (dir, entries) = worktree();
    fs::remove_dir_all(dir.path().join("src")).unwrap();
    put(dir.path(), "src", "now a file");
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
}

#[test]
fn a_flipped_executable_bit_differs() {
    let (dir, entries) = worktree();
    let tool = dir.path().join("bin/tool");
    fs::set_permissions(tool, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
    let (dir, entries) = worktree();
    let file = dir.path().join("a.txt");
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
}

#[test]
fn a_root_that_cannot_be_listed_is_an_io_error() {
    let dir = TempDir::new().unwrap();
    let result = walk(&dir.path().join("gone"), &[], LATER);
    assert!(matches!(result, Err(Error::Io { .. })), "{result:?}");
}

#[test]
fn a_directory_that_cannot_be_listed_is_an_io_error_never_empty() {
    let dir = TempDir::new().unwrap();
    let mut walk = Walk::new(&|| false, LATER, Rules::default());
    let result = walk.list(&dir.path().join("gone"));
    assert!(matches!(result, Err(Error::Io { .. })), "{result:?}");
    let file = dir.path().join("file");
    put(dir.path(), "file", "x");
    let result = walk.list(&file);
    assert!(matches!(result, Err(Error::Io { .. })), "{result:?}");
}

#[test]
fn an_entry_or_a_type_that_cannot_be_read_is_an_io_error_never_skipped() {
    let kind = fs::symlink_metadata(Path::new("/")).unwrap().file_type();
    let failed = || std::io::Error::other("unreadable");
    let mut walk = Walk::new(&|| false, LATER, Rules::default());
    let entry = walk.listed([Ok((b"a".to_vec(), Ok(kind))), Err(failed())].into_iter());
    assert!(matches!(entry, Err(Error::Io { .. })), "{entry:?}");
    let kind_failed = walk.listed([Ok((b"a".to_vec(), Err(failed())))].into_iter());
    assert!(
        matches!(kind_failed, Err(Error::Io { .. })),
        "{kind_failed:?}"
    );
    let listed = walk.listed([Ok((b"a".to_vec(), Ok(kind)))].into_iter());
    assert_eq!(listed.unwrap().keys().collect::<Vec<_>>(), [b"a"]);
}

#[test]
fn the_hashed_bytes_add_up_across_files() {
    let mut walk = Walk::new(&|| false, LATER, Rules::default());
    walk.spend(MAX_HASHED / 2).unwrap();
    walk.spend(MAX_HASHED / 2).unwrap();
    assert!(matches!(walk.spend(1), Err(Error::TooLarge(_))));
}

#[test]
fn a_link_is_read_as_a_link_and_never_followed() {
    let (dir, mut entries) = worktree();
    fs::remove_file(dir.path().join("link")).unwrap();
    symlink("/etc/passwd", dir.path().join("link")).unwrap();
    entries[2] = staged(dir.path(), "link");
    assert_eq!(entries[2].id, blob(b"/etc/passwd"));
    assert!(walk(dir.path(), &entries, EARLIER).unwrap());
    entries[2].id = blob(b"a.txt");
    assert!(!walk(dir.path(), &entries, EARLIER).unwrap());
}

#[test]
fn a_link_where_a_file_is_tracked_differs_and_the_reverse() {
    let (dir, entries) = worktree();
    fs::remove_file(dir.path().join("a.txt")).unwrap();
    symlink("link", dir.path().join("a.txt")).unwrap();
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
    let (dir, entries) = worktree();
    fs::remove_file(dir.path().join("link")).unwrap();
    put(dir.path(), "link", "a.txt");
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
}

#[test]
fn a_directory_reached_through_a_link_is_never_entered() {
    let (dir, entries) = worktree();
    let root = dir.path();
    fs::rename(root.join("src"), root.join("real")).unwrap();
    symlink("real", root.join("src")).unwrap();
    let mut rules = Rules::default();
    rules.push(b"", parse(b"/real/\n").unwrap());
    assert!(!walk_with(root, &entries, LATER, rules).unwrap());
}

#[test]
fn an_untracked_file_or_link_differs_unless_ignored() {
    let (dir, entries) = worktree();
    put(dir.path(), "new.txt", "x");
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
    let mut rules = Rules::default();
    rules.push(b"", parse(b"*.txt\n").unwrap());
    assert!(walk_with(dir.path(), &entries, LATER, rules).unwrap());
    fs::remove_file(dir.path().join("new.txt")).unwrap();
    symlink("nowhere", dir.path().join("dangling")).unwrap();
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
}

#[test]
fn an_untracked_directory_of_ignored_files_or_none_matches() {
    let (dir, entries) = worktree();
    put(dir.path(), "out/x.log", "log");
    put(dir.path(), ".gitignore", "*.log\n");
    fs::create_dir(dir.path().join("empty")).unwrap();
    let mut entries = entries;
    entries.insert(0, staged(dir.path(), ".gitignore"));
    assert!(walk(dir.path(), &entries, LATER).unwrap());
    put(dir.path(), "out/y.txt", "kept");
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
}

#[test]
fn an_ignored_tracked_directory_hides_its_untracked_files() {
    let (dir, mut entries) = worktree();
    put(dir.path(), ".gitignore", "src/\n");
    put(dir.path(), "src/new.rs", "untracked");
    put(dir.path(), "src/.gitignore", "!never-parsed\n");
    entries.insert(0, staged(dir.path(), ".gitignore"));
    assert!(walk(dir.path(), &entries, LATER).unwrap());
}

#[test]
fn a_nested_gitignore_applies_below_its_directory() {
    let (dir, mut entries) = worktree();
    put(dir.path(), "src/.gitignore", "/target/\n");
    put(dir.path(), "src/target/x", "built");
    entries.insert(3, staged(dir.path(), "src/.gitignore"));
    assert!(walk(dir.path(), &entries, LATER).unwrap());
    put(dir.path(), "target/x", "not below src");
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
}

#[test]
fn a_rule_or_attribute_the_walk_does_not_follow_is_unknown() {
    let (dir, entries) = worktree();
    put(dir.path(), ".gitignore", "!keep\n");
    unsupported(walk(dir.path(), &entries, LATER));
    fs::remove_file(dir.path().join(".gitignore")).unwrap();
    put(dir.path(), "src/.gitattributes", "* text=auto\n");
    unsupported(walk(dir.path(), &entries, LATER));
}

#[test]
fn a_nested_repository_or_a_special_file_is_unknown() {
    let (dir, entries) = worktree();
    fs::create_dir_all(dir.path().join("src/.git")).unwrap();
    unsupported(walk(dir.path(), &entries, LATER));
    let (dir, _) = worktree();
    let device = fs::symlink_metadata("/dev/null").unwrap().file_type();
    let listed = [(b"pipe".to_vec(), device)].into_iter().collect();
    let mut walk = Walk::new(&|| false, LATER, Rules::default());
    unsupported(walk.untracked(dir.path(), b"", &Dir::new(), &listed));
}

#[test]
fn a_submodule_left_uninitialized_matches_and_one_checked_out_is_unknown() {
    let (dir, mut entries) = worktree();
    let mut sub = staged(dir.path(), "a.txt");
    sub.path = b"sub".to_vec();
    sub.mode = GITLINK;
    entries.push(sub);
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
    put(dir.path(), "sub", "a file");
    assert!(!walk(dir.path(), &entries, LATER).unwrap());
    fs::remove_file(dir.path().join("sub")).unwrap();
    fs::create_dir(dir.path().join("sub")).unwrap();
    assert!(walk(dir.path(), &entries, LATER).unwrap());
    put(dir.path(), "sub/file", "checked out");
    unsupported(walk(dir.path(), &entries, LATER));
}

#[test]
fn hashing_past_the_cap_is_too_large() {
    let dir = TempDir::new().unwrap();
    let big = dir.path().join("big");
    File::create(&big).unwrap().set_len(MAX_HASHED + 1).unwrap();
    let entry = Entry {
        path: b"big".to_vec(),
        mode: REGULAR,
        id: [0; 20],
        stat: stat_of(&fs::metadata(&big).unwrap()),
    };
    let result = walk(dir.path(), &[entry], EARLIER);
    assert!(matches!(result, Err(Error::TooLarge(_))), "{result:?}");
}

#[test]
fn untracked_nesting_past_the_depth_bound_is_too_large() {
    let (dir, entries) = worktree();
    fs::create_dir_all(dir.path().join("d/".repeat(MAX_DEPTH + 1))).unwrap();
    let result = walk(dir.path(), &entries, LATER);
    assert!(matches!(result, Err(Error::TooLarge(_))), "{result:?}");
}

#[test]
fn listing_past_the_entry_bound_is_too_large() {
    let (dir, entries) = worktree();
    let tracked = nest(&entries).unwrap();
    let mut walk = Walk::new(&|| false, LATER, Rules::default());
    walk.entries_left = 2;
    let result = walk.root(dir.path(), &tracked);
    assert!(matches!(result, Err(Error::TooLarge(_))), "{result:?}");
}

/// A file of `/proc` says it is empty and then gives bytes: it is read
/// as one that changed while it was read.
#[cfg(target_os = "linux")]
#[test]
fn a_file_whose_length_changes_while_read_is_changed() {
    let mut walk = Walk::new(&|| false, LATER, Rules::default());
    let result = walk.hash(Path::new("/proc/self/status"));
    assert!(matches!(result, Err(Error::Changed)), "{result:?}");
}

#[test]
fn the_deadline_stops_the_walk() {
    let (dir, entries) = worktree();
    let tracked = nest(&entries).unwrap();
    let result = Walk::new(&|| true, LATER, Rules::default()).root(dir.path(), &tracked);
    assert!(matches!(result, Err(Error::Deadline)));
}

/// A deadline that passes once it has been asked more than `polls`
/// times, counting each ask in `asked`.
fn after(asked: &std::cell::Cell<u32>, polls: u32) -> impl Fn() -> bool + '_ {
    move || {
        asked.set(asked.get() + 1);
        asked.get() > polls
    }
}

#[test]
fn the_deadline_stops_a_hash_between_chunks() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("big");
    let data = vec![b'x'; 3 * CHUNK];
    fs::write(&path, &data).unwrap();
    let asked = std::cell::Cell::new(0_u32);
    let deadline = after(&asked, 1);
    let result = Walk::new(&deadline, LATER, Rules::default()).hash(&path);
    assert!(matches!(result, Err(Error::Deadline)), "{result:?}");
    assert_eq!(asked.get(), 2, "it stops on the ask after the first chunk");
    let asked = std::cell::Cell::new(0_u32);
    let deadline = after(&asked, u32::MAX);
    let id = Walk::new(&deadline, LATER, Rules::default()).hash(&path);
    assert_eq!(id.unwrap(), blob(&data));
    assert_eq!(asked.get(), 4, "asked before each chunk and before the end");
}

/// What a path holds and its stat data: a file's bytes, a link's
/// target, nothing for a directory.
type Stamp = (u32, Stat, Vec<u8>);

/// Every path under `dir`, `dir` and each directory included, with its
/// mode, stat data and contents.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Stamp> {
    let mut seen = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(path) = pending.pop() {
        let meta = fs::symlink_metadata(&path).unwrap();
        let contents = if meta.is_dir() {
            pending.extend(fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            Vec::new()
        } else if meta.is_symlink() {
            fs::read_link(&path).unwrap().into_os_string().into_vec()
        } else {
            fs::read(&path).unwrap()
        };
        seen.insert(path, (meta.mode(), stat_of(&meta), contents));
    }
    seen
}

#[test]
fn a_walk_writes_nothing() {
    let (dir, mut entries) = worktree();
    put(dir.path(), ".gitignore", "*.log\n");
    entries.insert(0, staged(dir.path(), ".gitignore"));
    put(dir.path(), "out/x.log", "ignored");
    fs::create_dir(dir.path().join("empty")).unwrap();
    let before = snapshot(dir.path());
    assert!(before.contains_key(&dir.path().join(".git/HEAD")));
    assert!(walk(dir.path(), &entries, EARLIER).unwrap());
    assert!(walk(dir.path(), &entries, LATER).unwrap());
    assert_eq!(snapshot(dir.path()), before);
    put(dir.path(), "new.txt", "untracked");
    let differing = snapshot(dir.path());
    assert_ne!(differing, before, "the snapshot sees a write");
    assert!(!walk(dir.path(), &entries, EARLIER).unwrap());
    assert_eq!(snapshot(dir.path()), differing);
}
