//! The walk of a worktree against its index (REC-27): whether every
//! tracked file is what the index stages, and no untracked file is left
//! that the ignore rules do not ignore.
//!
//! The walk lists each directory itself from the worktree's root down,
//! so it never follows a symbolic link: a link is an entry of its
//! directory, compared as a link and hashed as its target's text, and a
//! directory reached through one is never entered. Each directory is
//! held open while its entries are read, through [`Pinned`], so one
//! swapped for a link mid-walk sends no read outside the worktree
//! (SEC-18). It does not enter a `.git`. It trusts the stat data git recorded for a file, as git does,
//! except for a racy entry, one changed no earlier than the index was
//! written, which is hashed. It writes nothing.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, FileType, Metadata};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::deadline::check;
use crate::fsio::{Pinned, open_checked, read_limited};
use crate::ignore::{self, Rules};
use crate::index::{EXECUTABLE, Entry, GITLINK, SYMLINK, Stat};
use crate::sha1::Sha1;
use crate::tree_build::{Dir, MAX_DEPTH, Node};
use crate::{Deadline, Error, attributes};

/// The most bytes hashed in one walk; past it the state is unknown.
pub(crate) const MAX_HASHED: u64 = 64 << 20;

/// The most directory entries one walk lists.
pub(crate) const MAX_ENTRIES: usize = 1_000_000;

/// The largest ignore or attribute file read.
pub(crate) const MAX_RULES_FILE: u64 = 1 << 20;

/// The bytes read from a file at a time.
const CHUNK: usize = 64 << 10;

/// What `lstat` says of a file, cut to 32 bits per field as git stores
/// it, and so compares it.
pub(crate) fn stat_of(meta: &Metadata) -> Stat {
    Stat {
        ctime: (meta.ctime() as u32, meta.ctime_nsec() as u32),
        mtime: (meta.mtime() as u32, meta.mtime_nsec() as u32),
        dev: meta.dev() as u32,
        ino: meta.ino() as u32,
        uid: meta.uid(),
        gid: meta.gid(),
        size: meta.size() as u32,
    }
}

/// A directory's entries by name, with their type as `lstat` gives it.
type Listing = BTreeMap<Vec<u8>, FileType>;

/// One entry as a directory read gives it: its name and its type.
type ListedEntry = io::Result<(Vec<u8>, io::Result<FileType>)>;

/// `rel` and `name` joined by a `/`, or `name` at the root.
fn join(rel: &[u8], name: &[u8]) -> Vec<u8> {
    if rel.is_empty() {
        name.to_vec()
    } else {
        [rel, b"/", name].concat()
    }
}

/// A walk of one worktree.
pub(crate) struct Walk<'a> {
    deadline: &'a dyn Deadline,
    /// When the index was written, as (seconds, nanoseconds).
    written: (u32, u32),
    rules: Rules,
    hashed: u64,
    /// The directory entries the walk may still list.
    entries_left: usize,
}

impl<'a> Walk<'a> {
    /// A walk under `deadline`, of an index written at `written`, with
    /// `rules` already in force (`info/exclude`).
    pub(crate) fn new(deadline: &'a dyn Deadline, written: (u32, u32), rules: Rules) -> Self {
        Self {
            deadline,
            written,
            rules,
            hashed: 0,
            entries_left: MAX_ENTRIES,
        }
    }

    /// Whether the worktree at `root`, its links resolved, holds exactly
    /// `tracked` and no untracked file the rules do not ignore.
    ///
    /// # Errors
    ///
    /// Whatever leaves that undecided: [`Error::Deadline`],
    /// [`Error::TooLarge`] past a bound, [`Error::Unsupported`] for a
    /// rule, a submodule or a file this walk does not follow, and
    /// [`Error::Io`].
    pub(crate) fn root(&mut self, root: &Path, tracked: &Dir<'_>) -> Result<bool, Error> {
        let root = fs::canonicalize(root).map_err(Error::io("a worktree directory"))?;
        self.dir(&root, b"", tracked, false)
    }

    /// Whether the directory `abs`, at `rel` below the root, holds
    /// exactly `tracked` and, unless it is `ignored`, no untracked file
    /// the rules do not ignore.
    fn dir(
        &mut self,
        abs: &Path,
        rel: &[u8],
        tracked: &Dir<'_>,
        ignored: bool,
    ) -> Result<bool, Error> {
        if rel.split(|&b| b == b'/').count() > MAX_DEPTH {
            return Err(Error::TooLarge("worktree depth"));
        }
        let pinned = Pinned::open(abs)?;
        let abs = pinned.path();
        let listed = self.list(abs)?;
        if let Some(text) = read_limited(abs, ".gitattributes", MAX_RULES_FILE)? {
            attributes::check(&text)?;
        }
        let patterns = match read_limited(abs, ".gitignore", MAX_RULES_FILE)? {
            Some(text) if !ignored => ignore::parse(&text)?,
            _ => Vec::new(),
        };
        self.rules.push(rel, patterns);
        let same = self.tracked(abs, rel, tracked, &listed, ignored);
        let same = match same {
            Ok(true) if !ignored => self.untracked(abs, rel, tracked, &listed),
            other => other,
        };
        self.rules.pop();
        same
    }

    /// The entries of the directory `dir`, by name, with their type as
    /// `lstat` gives it. A directory that cannot be listed is an error,
    /// never read as empty.
    fn list(&mut self, dir: &Path) -> Result<Listing, Error> {
        let entries = fs::read_dir(dir).map_err(Error::io("a worktree directory"))?;
        self.listed(entries.map(|entry| {
            entry.map(|entry| (entry.file_name().as_bytes().to_vec(), entry.file_type()))
        }))
    }

    /// The listing of `entries`, each a name and its type as a directory
    /// read gives them. An entry or a type that cannot be read is an
    /// error, never skipped.
    fn listed(&mut self, entries: impl Iterator<Item = ListedEntry>) -> Result<Listing, Error> {
        let mut listed = BTreeMap::new();
        for entry in entries {
            check(self.deadline)?;
            let (name, kind) = entry.map_err(Error::io("a worktree directory"))?;
            self.entries_left = self
                .entries_left
                .checked_sub(1)
                .ok_or(Error::TooLarge("worktree entries"))?;
            let kind = kind.map_err(Error::io("a worktree directory"))?;
            listed.insert(name, kind);
        }
        Ok(listed)
    }

    /// Whether every tracked entry of the directory `abs` is on disk as
    /// the index stages it.
    fn tracked(
        &mut self,
        abs: &Path,
        rel: &[u8],
        tracked: &Dir<'_>,
        listed: &Listing,
        ignored: bool,
    ) -> Result<bool, Error> {
        for (&name, node) in tracked {
            check(self.deadline)?;
            let Some(&kind) = listed.get(name) else {
                return Ok(false);
            };
            let path = abs.join(OsStr::from_bytes(name));
            let same = match node {
                Node::Leaf(entry) => self.leaf(&path, entry, kind)?,
                Node::Dir(_) if !kind.is_dir() => false,
                Node::Dir(children) => {
                    let child = join(rel, name);
                    let below = ignored || self.rules.ignored(&child, true, self.deadline)?;
                    self.dir(&path, &child, children, below)?
                }
            };
            if !same {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether the directory `abs` holds no untracked file the rules do
    /// not ignore. An untracked directory is entered, as git does, so
    /// one that holds only ignored files leaves the worktree matching.
    fn untracked(
        &mut self,
        abs: &Path,
        rel: &[u8],
        tracked: &Dir<'_>,
        listed: &Listing,
    ) -> Result<bool, Error> {
        for (name, kind) in listed {
            if tracked.contains_key(name.as_slice()) || (rel.is_empty() && name == b".git") {
                continue;
            }
            check(self.deadline)?;
            if name == b".git" {
                return Err(Error::Unsupported("nested repository"));
            }
            let child = join(rel, name);
            if self.rules.ignored(&child, kind.is_dir(), self.deadline)? {
                continue;
            }
            if kind.is_dir() {
                let path = abs.join(OsStr::from_bytes(name));
                if !self.dir(&path, &child, &Dir::new(), false)? {
                    return Ok(false);
                }
            } else if kind.is_file() || kind.is_symlink() {
                return Ok(false);
            } else {
                return Err(Error::Unsupported("special file in the worktree"));
            }
        }
        Ok(true)
    }

    /// Whether the tracked `entry`, on disk at `path` with `kind`, is
    /// what the index stages.
    fn leaf(&mut self, path: &Path, entry: &Entry, kind: FileType) -> Result<bool, Error> {
        match entry.mode {
            GITLINK => submodule(path, kind),
            SYMLINK if kind.is_symlink() => {
                let target = fs::read_link(path).map_err(Error::io("a worktree link"))?;
                let text = target.as_os_str().as_bytes();
                self.spend(text.len() as u64)?;
                let mut sha = Sha1::new();
                sha.update(format!("blob {}\0", text.len()).as_bytes());
                sha.update(text);
                Ok(sha.finish() == entry.id)
            }
            SYMLINK => Ok(false),
            _ if kind.is_file() => self.file(path, entry),
            _ => Ok(false),
        }
    }

    /// Whether the regular file at `path` is the tracked `entry`: its
    /// executable bit as staged, and its stat data as git recorded it
    /// unless the entry is racy, else its bytes hashed.
    fn file(&mut self, path: &Path, entry: &Entry) -> Result<bool, Error> {
        let meta = fs::symlink_metadata(path).map_err(Error::io("a worktree file"))?;
        if (meta.mode() & 0o100 != 0) != (entry.mode == EXECUTABLE) {
            return Ok(false);
        }
        if stat_of(&meta) == entry.stat && entry.stat.mtime < self.written {
            return Ok(true);
        }
        Ok(self.hash(path)? == entry.id)
    }

    /// The blob id of the regular file at `path`, read without following
    /// a link.
    fn hash(&mut self, path: &Path) -> Result<[u8; 20], Error> {
        let file = open_checked(path)?;
        let len = file.metadata().map_err(Error::io("a worktree file"))?.len();
        self.spend(len)?;
        let mut sha = Sha1::new();
        sha.update(format!("blob {len}\0").as_bytes());
        let mut reader = file.take(len.saturating_add(1));
        let mut chunk = vec![0; usize::try_from(len).map_or(CHUNK, |len| len.clamp(1, CHUNK))];
        let mut read = 0_u64;
        loop {
            check(self.deadline)?;
            let n = reader
                .read(&mut chunk)
                .map_err(Error::io("a worktree file"))?;
            if n == 0 {
                break;
            }
            read += n as u64;
            sha.update(&chunk[..n]);
        }
        if read != len {
            return Err(Error::Changed);
        }
        Ok(sha.finish())
    }

    /// Counts `bytes` more hashed, which fails past [`MAX_HASHED`].
    fn spend(&mut self, bytes: u64) -> Result<(), Error> {
        self.hashed = self.hashed.saturating_add(bytes);
        if self.hashed > MAX_HASHED {
            return Err(Error::TooLarge("worktree bytes hashed"));
        }
        Ok(())
    }
}

/// Whether a submodule's entry, on disk at `path` with `kind`, is as an
/// uninitialized submodule leaves it: an empty directory. A submodule
/// checked out is not followed.
fn submodule(path: &Path, kind: FileType) -> Result<bool, Error> {
    if !kind.is_dir() {
        return Ok(false);
    }
    let pinned = Pinned::open(path)?;
    let mut entries = fs::read_dir(pinned.path()).map_err(Error::io("a worktree directory"))?;
    if entries.next().is_some() {
        return Err(Error::Unsupported("submodule"));
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
