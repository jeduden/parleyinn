//! A file of the default branch's tip, read from the clone's objects
//! alone (REC-27): the default branch's list of checks a planned check's
//! command names. The worktree is never read, so a path cannot leave the
//! tree it names: each of its parts is looked up as an entry of a tree
//! object, and a path with a `.`, `..` or empty part is refused before
//! any object is read, whatever entry names a tree holds.

use std::path::Path;

use crate::deadline::check;
use crate::object::Kind;
use crate::objects::Objects;
use crate::repo::Repo;
use crate::walk::tree_of;
use crate::{CommitId, Deadline, Error, refs};

const BAD_TREE: Error = Error::Corrupt("tree entry is invalid");
const WRONG_KIND: Error = Error::Corrupt("object is not of the kind that names it");

/// The length of an object id inside a tree entry.
const ID_LEN: usize = 20;

/// The tree's entry modes of a file: a regular file and an executable one.
const FILE_MODES: [&[u8]; 2] = [b"100644", b"100755"];

/// The tree's entry mode of a directory.
const TREE_MODE: &[u8] = b"40000";

/// The bytes of the file at `path`, `/`-separated parts from the tree's
/// top, in the tree of the default branch's tip of the clone whose git
/// directory is `git_dir`; none when the branch has no commit or `path`
/// names no regular file of that tree, or has a `.`, `..` or empty
/// part. A symbolic link or a submodule there is no file: neither is
/// followed.
///
/// # Errors
///
/// [`Error::Missing`] for an object a tree names that the clone lacks;
/// [`Error::Corrupt`] for one that is not of the kind that names it, or
/// a tree that does not parse; [`Error::Deadline`] once `deadline`
/// passes, asked before each object is read; the errors of reading the
/// references and the objects.
pub(crate) fn read(
    git_dir: &Path,
    path: &str,
    deadline: &dyn Deadline,
) -> Result<Option<Vec<u8>>, Error> {
    if !plain(path) {
        return Ok(None);
    }
    let repo = Repo::open(git_dir)?;
    let Some(tip) = refs::default_branch_tip(&repo, deadline)? else {
        return Ok(None);
    };
    let objects = Objects::open(&repo.objects_dir())?;
    let mut id = tree_of(&object(&objects, &tip, Kind::Commit, deadline)?)?;
    // A split always yields a first part, the empty one for "".
    let mut parts = path.split('/');
    let mut name = parts.next().unwrap_or_default();
    loop {
        let tree = object(&objects, &id, Kind::Tree, deadline)?;
        let Some((mode, entry)) = entry(&tree, name.as_bytes())? else {
            return Ok(None);
        };
        match parts.next() {
            Some(next) if mode == TREE_MODE => (id, name) = (entry, next),
            None if FILE_MODES.contains(&mode) => {
                return object(&objects, &entry, Kind::Blob, deadline).map(Some);
            }
            _ => return Ok(None),
        }
    }
}

/// Whether every `/`-separated part of `path` is a plain name: none
/// empty, `.` or `..`, which git writes in no tree.
fn plain(path: &str) -> bool {
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// The bytes of the object `id`, which must be of `kind`, the deadline
/// asked first.
fn object(
    objects: &Objects,
    id: &CommitId,
    kind: Kind,
    deadline: &dyn Deadline,
) -> Result<Vec<u8>, Error> {
    check(deadline)?;
    let object = objects
        .read(id)?
        .ok_or_else(|| Error::Missing(id.clone()))?;
    if object.kind == kind {
        Ok(object.data)
    } else {
        Err(WRONG_KIND)
    }
}

/// The mode and object of the entry `name` of the tree whose bytes are
/// `tree`, each entry `<mode> <name>\0<20-byte id>`; none when it has
/// no such entry.
///
/// # Errors
///
/// [`Error::Corrupt`] for an entry that does not parse.
fn entry<'t>(tree: &'t [u8], name: &[u8]) -> Result<Option<(&'t [u8], CommitId)>, Error> {
    let mut rest = tree;
    while !rest.is_empty() {
        let space = rest.iter().position(|&b| b == b' ').ok_or(BAD_TREE)?;
        let nul = rest.iter().position(|&b| b == 0).ok_or(BAD_TREE)?;
        let id: &[u8; ID_LEN] = rest
            .get(nul + 1..nul + 1 + ID_LEN)
            .and_then(|id| id.try_into().ok())
            .ok_or(BAD_TREE)?;
        if space > nul {
            return Err(BAD_TREE);
        }
        if &rest[space + 1..nul] == name {
            return Ok(Some((&rest[..space], CommitId::from_bytes(id))));
        }
        rest = &rest[nul + 1 + ID_LEN..];
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
