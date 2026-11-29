//! The trees an index implies, built as git builds them, so the root's
//! id can be compared with the checked-out commit's tree (REC-27).

use std::collections::BTreeMap;

use crate::deadline::check;
use crate::index::{EXECUTABLE, Entry, GITLINK, SYMLINK};
use crate::{CommitId, Deadline, Error, sha1};

/// The deepest path followed, in components. The bound keeps a hostile
/// index from recursing without limit.
pub(crate) const MAX_DEPTH: usize = 256;

const CONFLICT: Error = Error::Corrupt("index names a path both as a file and a directory");

/// A tracked path: an entry, or a directory of them by name.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Node<'a> {
    Leaf(&'a Entry),
    Dir(Dir<'a>),
}

/// The tracked entries of one directory, by name.
pub(crate) type Dir<'a> = BTreeMap<&'a [u8], Node<'a>>;

/// The directory tree of `entries`.
///
/// # Errors
///
/// [`Error::Corrupt`] for a path both a file and a directory;
/// [`Error::TooLarge`] for one past [`MAX_DEPTH`].
pub(crate) fn nest(entries: &[Entry]) -> Result<Dir<'_>, Error> {
    let mut root = Dir::new();
    for entry in entries {
        let parts: Vec<&[u8]> = entry.path.split(|&b| b == b'/').collect();
        if parts.len() > MAX_DEPTH {
            return Err(Error::TooLarge("index path depth"));
        }
        let (name, parents) = parts.split_last().ok_or(CONFLICT)?;
        let mut dir = &mut root;
        for part in parents {
            match dir.entry(part).or_insert_with(|| Node::Dir(Dir::new())) {
                Node::Dir(children) => dir = children,
                Node::Leaf(_) => return Err(CONFLICT),
            }
        }
        if dir.insert(name, Node::Leaf(entry)).is_some() {
            return Err(CONFLICT);
        }
    }
    Ok(root)
}

/// The mode a tree object spells for `node`.
fn mode(node: &Node<'_>) -> &'static str {
    match node {
        Node::Dir(_) => "40000",
        Node::Leaf(entry) => match entry.mode {
            EXECUTABLE => "100755",
            SYMLINK => "120000",
            GITLINK => "160000",
            _ => "100644",
        },
    }
}

/// The id of the tree object `dir` is: its entries in git's order, in
/// which a directory sorts as its name followed by `/`.
///
/// # Errors
///
/// [`Error::Deadline`] once `deadline` passes, asked once a directory.
pub(crate) fn tree_id(dir: &Dir<'_>, deadline: &dyn Deadline) -> Result<CommitId, Error> {
    check(deadline)?;
    let mut rows: Vec<(Vec<u8>, &'static str, [u8; 20])> = Vec::with_capacity(dir.len());
    for (name, node) in dir {
        let mut key = name.to_vec();
        let id = match node {
            Node::Leaf(entry) => entry.id,
            Node::Dir(children) => {
                key.push(b'/');
                tree_id(children, deadline)?.to_bytes()
            }
        };
        rows.push((key, mode(node), id));
    }
    rows.sort();
    let mut body = Vec::new();
    for (mut key, mode, id) in rows {
        if key.last() == Some(&b'/') {
            key.pop();
        }
        body.extend(mode.as_bytes());
        body.push(b' ');
        body.extend(key);
        body.push(0);
        body.extend(id);
    }
    Ok(sha1::object_id("tree", &body))
}

#[cfg(test)]
mod tests;
