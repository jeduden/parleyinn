use super::{Dir, MAX_DEPTH, Node, nest};
use crate::fixture::index::file;
use crate::index::{EXECUTABLE, Entry, GITLINK, SYMLINK};
use crate::sha1::object_id;
use crate::{CommitId, Error};

/// The id of the tree `dir` is, under a deadline that never passes.
fn tree_id(dir: &Dir<'_>) -> CommitId {
    super::tree_id(dir, &|| false).unwrap()
}

fn with_mode(mut entry: Entry, mode: u32) -> Entry {
    entry.mode = mode;
    entry
}

/// A tree object's body from its rows, in the order given.
fn body(rows: &[(&str, &str, [u8; 20])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (mode, name, id) in rows {
        out.extend(format!("{mode} {name}\0").as_bytes());
        out.extend(id);
    }
    out
}

#[test]
fn no_entries_build_the_empty_tree() {
    let id = tree_id(&nest(&[]).unwrap());
    assert_eq!(id.as_str(), "4b825dc642cb6eb9a060e54bf8d69288fbee4904");
}

#[test]
fn each_mode_is_spelled_as_git_spells_it() {
    let entries = [
        file("a", [1; 20]),
        with_mode(file("b", [2; 20]), EXECUTABLE),
        with_mode(file("c", [3; 20]), SYMLINK),
        with_mode(file("d", [4; 20]), GITLINK),
    ];
    let expected = body(&[
        ("100644", "a", [1; 20]),
        ("100755", "b", [2; 20]),
        ("120000", "c", [3; 20]),
        ("160000", "d", [4; 20]),
    ]);
    assert_eq!(
        tree_id(&nest(&entries).unwrap()),
        object_id("tree", &expected)
    );
}

#[test]
fn a_directory_sorts_as_its_name_and_a_slash() {
    let entries = [
        file("a-b", [1; 20]),
        file("a.c", [2; 20]),
        file("a/x", [3; 20]),
        file("a0", [4; 20]),
    ];
    let sub = object_id("tree", &body(&[("100644", "x", [3; 20])]));
    let expected = body(&[
        ("100644", "a-b", [1; 20]),
        ("100644", "a.c", [2; 20]),
        ("40000", "a", sub.to_bytes()),
        ("100644", "a0", [4; 20]),
    ]);
    assert_eq!(
        tree_id(&nest(&entries).unwrap()),
        object_id("tree", &expected)
    );
}

#[test]
fn entries_nest_by_directory() {
    let entries = [file("a/b/c", [1; 20]), file("a/d", [2; 20])];
    let root = nest(&entries).unwrap();
    let Some(Node::Dir(a)) = root.get(b"a".as_slice()) else {
        panic!("a is a directory")
    };
    assert!(matches!(a.get(b"b".as_slice()), Some(Node::Dir(_))));
    assert_eq!(a.get(b"d".as_slice()), Some(&Node::Leaf(&entries[1])));
}

#[test]
fn a_path_both_a_file_and_a_directory_is_corrupt() {
    for entries in [
        [file("a", [1; 20]), file("a/b", [1; 20])],
        [file("a/b", [1; 20]), file("a", [1; 20])],
        [file("a", [1; 20]), file("a", [1; 20])],
    ] {
        assert!(matches!(nest(&entries), Err(Error::Corrupt(_))));
    }
}

#[test]
fn a_path_past_the_depth_bound_is_too_large() {
    let deep = vec!["d"; MAX_DEPTH + 1].join("/");
    assert!(matches!(
        nest(&[file(&deep, [1; 20])]),
        Err(Error::TooLarge(_))
    ));
    let deepest = vec!["d"; MAX_DEPTH].join("/");
    assert!(nest(&[file(&deepest, [1; 20])]).is_ok());
}

#[test]
fn the_deadline_stops_a_tree_build() {
    let entries = [file("a/b", [1; 20])];
    let result = super::tree_id(&nest(&entries).unwrap(), &|| true);
    assert!(matches!(result, Err(Error::Deadline)));
}
