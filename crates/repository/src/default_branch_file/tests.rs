use std::cell::Cell;
use std::fs;
use std::path::Path;

use testkit::TempDir;

use super::*;
use crate::fixture::put_object;

fn write(git: &Path, name: &str, content: &str) {
    let path = git.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// A tree of `entries`, each its mode, name and object, stored in `git`.
fn tree(git: &Path, entries: &[(&str, &str, &CommitId)]) -> CommitId {
    let mut body = Vec::new();
    for (mode, name, id) in entries {
        body.extend(format!("{mode} {name}\0").as_bytes());
        body.extend(id.to_bytes());
    }
    put_object(&git.join("objects"), "tree", &body)
}

fn blob(git: &Path, bytes: &[u8]) -> CommitId {
    put_object(&git.join("objects"), "blob", bytes)
}

/// A commit of `tree`, stored in `git`.
fn commit_of(git: &Path, tree: &CommitId) -> CommitId {
    let body = format!("tree {}\n\nthe tip\n", tree.as_str());
    put_object(&git.join("objects"), "commit", body.as_bytes())
}

/// A clone whose default branch's tip holds `.parinn/checks` and a
/// few entries that are no file: a link, a submodule and a directory.
fn clone() -> TempDir {
    let dir = TempDir::new().unwrap();
    let git = dir.path();
    let checks = blob(git, b"fmt|cargo fmt\n");
    let target = blob(git, b"checks");
    let parinn = tree(
        git,
        &[
            ("100644", "checks", &checks),
            ("120000", "link", &target),
            ("100755", "run", &checks),
        ],
    );
    let gitlink = CommitId::from_bytes(&[7; 20]);
    let top = tree(
        git,
        &[
            ("40000", ".parinn", &parinn),
            ("100644", "README", &target),
            ("160000", "sub", &gitlink),
        ],
    );
    let tip = commit_of(git, &top);
    write(git, "HEAD", "ref: refs/heads/main\n");
    write(git, "refs/heads/main", &format!("{}\n", tip.as_str()));
    dir
}

/// The file at `path`, read through the crate's own entry point.
fn read_at(git: &Path, path: &str) -> Result<Option<Vec<u8>>, Error> {
    crate::default_branch_file(git, path, &|| false)
}

#[test]
fn a_file_of_the_default_branchs_tip_is_read_from_its_objects() {
    let dir = clone();

    assert_eq!(
        read_at(dir.path(), ".parinn/checks").unwrap(),
        Some(b"fmt|cargo fmt\n".to_vec())
    );
    assert_eq!(
        read_at(dir.path(), ".parinn/run").unwrap(),
        Some(b"fmt|cargo fmt\n".to_vec()),
        "an executable file is a file"
    );
    assert_eq!(
        read_at(dir.path(), "README").unwrap(),
        Some(b"checks".to_vec())
    );
}

#[test]
fn a_path_that_names_no_file_of_the_tip_reads_nothing() {
    let dir = clone();
    for path in [
        "",
        "/",
        "missing",
        ".parinn",
        ".parinn/",
        ".parinn/missing",
        ".parinn/link",
        "sub",
        "sub/x",
        "README/x",
        "./.parinn/checks",
        ".parinn/./checks",
        ".parinn/../README",
        "/.parinn/checks",
        ".parinn//checks",
        ".PARINN/checks",
    ] {
        assert_eq!(read_at(dir.path(), path).unwrap(), None, "{path:?}");
    }
}

#[test]
fn the_remotes_default_branch_is_the_one_read() {
    let dir = clone();
    let git = dir.path();
    let other = blob(git, b"lint|cargo clippy\n");
    let parinn = tree(git, &[("100644", "checks", &other)]);
    let top = tree(git, &[("40000", ".parinn", &parinn)]);
    let remote = commit_of(git, &top);
    write(
        git,
        "refs/remotes/origin/HEAD",
        "ref: refs/remotes/origin/main\n",
    );
    write(
        git,
        "refs/remotes/origin/main",
        &format!("{}\n", remote.as_str()),
    );

    assert_eq!(
        read_at(git, ".parinn/checks").unwrap(),
        Some(b"lint|cargo clippy\n".to_vec())
    );
}

#[test]
fn a_branch_with_no_commit_holds_no_file() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "HEAD", "ref: refs/heads/main\n");

    assert_eq!(read_at(dir.path(), ".parinn/checks").unwrap(), None);
}

#[test]
fn an_object_missing_or_of_another_kind_is_an_error() {
    let dir = TempDir::new().unwrap();
    let git = dir.path();
    let absent = CommitId::from_bytes(&[9; 20]);
    let notes = blob(git, b"not a tree");
    let top = tree(
        git,
        &[
            ("40000", "absent", &absent),
            ("40000", "blob", &notes),
            ("100644", "tree", &tree(git, &[])),
        ],
    );
    let tip = commit_of(git, &top);
    write(git, "HEAD", &format!("{}\n", tip.as_str()));

    assert!(matches!(
        read_at(git, "absent/x"),
        Err(Error::Missing(id)) if id == absent
    ));
    assert!(matches!(read_at(git, "blob/x"), Err(Error::Corrupt(_))));
    assert!(matches!(read_at(git, "tree"), Err(Error::Corrupt(_))));

    write(git, "HEAD", &format!("{}\n", notes.as_str()));
    assert!(matches!(read_at(git, "x"), Err(Error::Corrupt(_))));
}

#[test]
fn a_tree_that_does_not_parse_is_corrupt() {
    for body in [
        b"100644 name".to_vec(),
        b"100644name\0".to_vec(),
        [b"100644 a\0".as_slice(), &[1; 19]].concat(),
        [b"100644\0".as_slice(), &[b' '; 20]].concat(),
    ] {
        let dir = TempDir::new().unwrap();
        let git = dir.path();
        let top = put_object(&git.join("objects"), "tree", &body);
        let tip = commit_of(git, &top);
        write(git, "HEAD", &format!("{}\n", tip.as_str()));

        assert!(
            matches!(read_at(git, "z"), Err(Error::Corrupt(_))),
            "{body:?}"
        );
    }
}

#[test]
fn the_deadline_is_asked_before_each_object_is_read() {
    let dir = clone();
    // The commit, two trees and the file: four objects, four asks.
    for passes_after in 0..5 {
        let asked = Cell::new(0);
        let deadline = || {
            asked.set(asked.get() + 1);
            asked.get() > passes_after
        };

        let read = read(dir.path(), ".parinn/checks", &deadline);

        if passes_after < 4 {
            assert!(matches!(read, Err(Error::Deadline)), "{passes_after}");
        } else {
            assert!(read.unwrap().is_some());
        }
    }
}

#[test]
fn a_plain_path_has_no_empty_dot_or_dot_dot_part() {
    for path in [".parinn/checks", "checks", "a..b/.c/d."] {
        assert!(plain(path), "{path}");
    }
    for path in [
        "", "/", "/a", "a/", "a//b", ".", "..", "./a", "a/./b", "a/../b",
    ] {
        assert!(!plain(path), "{path:?}");
    }
}

#[test]
fn a_dot_a_dot_dot_or_an_empty_part_names_nothing_even_where_a_tree_holds_one() {
    let dir = TempDir::new().unwrap();
    let git = dir.path();
    let checks = blob(git, b"fmt|cargo fmt\n");
    let parinn = tree(git, &[("100644", "checks", &checks)]);
    // A crafted tree: git writes no entry of these names.
    let top = tree(
        git,
        &[
            ("40000", "", &parinn),
            ("40000", ".", &parinn),
            ("40000", "..", &parinn),
            ("100644", "x", &checks),
        ],
    );
    let tip = commit_of(git, &top);
    write(git, "HEAD", &format!("{}\n", tip.as_str()));
    let asked = Cell::new(0);
    let deadline = || {
        asked.set(asked.get() + 1);
        false
    };
    for path in ["/checks", "./checks", "../checks", "x/", "x/.", "x/.."] {
        assert_eq!(read(git, path, &deadline).unwrap(), None, "{path:?}");
    }

    assert_eq!(asked.get(), 0, "refused before any object is read");
    assert_eq!(
        read(git, "x", &deadline).unwrap(),
        Some(b"fmt|cargo fmt\n".to_vec())
    );
}
