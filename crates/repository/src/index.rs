//! The index: the file git keeps in the git directory of what it last
//! staged and saw of each tracked file (REC-27). Versions 2 and 3 of
//! its `DIRC` format are read, and the trailing SHA-1 is checked.
//!
//! What this crate cannot follow is refused, never guessed: version 4,
//! a split or sparse index, an entry git skips in the worktree or only
//! intends to add, an unmerged entry, and any extension git requires a
//! reader to know. An optional extension is skipped.

use crate::deadline::check;
use crate::sha1::Sha1;
use crate::{Deadline, Error};

/// The largest index read.
pub(crate) const MAX_INDEX: u64 = 64 << 20;

/// The longest path an entry may name.
pub(crate) const MAX_PATH: usize = 4096;

/// A regular file, a regular executable file, a symbolic link and a
/// submodule's commit: the modes an entry may have.
pub(crate) const REGULAR: u32 = 0o100_644;
pub(crate) const EXECUTABLE: u32 = 0o100_755;
pub(crate) const SYMLINK: u32 = 0o120_000;
pub(crate) const GITLINK: u32 = 0o160_000;

/// The bytes checksummed between two asks of the deadline.
const CHECKSUM_CHUNK: usize = 1 << 20;

const BAD: Error = Error::Corrupt("index is invalid");
const BAD_PATH: Error = Error::Corrupt("index names an invalid path");
const BAD_ORDER: Error = Error::Corrupt("index entries are out of order");

/// What git saw of a file's `lstat` when it last looked, each field cut
/// to 32 bits as git stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Stat {
    pub(crate) ctime: (u32, u32),
    pub(crate) mtime: (u32, u32),
    pub(crate) dev: u32,
    pub(crate) ino: u32,
    pub(crate) uid: u32,
    pub(crate) gid: u32,
    pub(crate) size: u32,
}

/// One tracked path, its mode, the blob or commit it is staged as, and
/// what git last saw of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) path: Vec<u8>,
    pub(crate) mode: u32,
    pub(crate) id: [u8; 20],
    pub(crate) stat: Stat,
}

/// A position in the index's bytes.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], Error> {
        let end = self.at.checked_add(len).ok_or(BAD)?;
        let bytes = self.data.get(self.at..end).ok_or(BAD)?;
        self.at = end;
        Ok(bytes)
    }

    fn u32(&mut self) -> Result<u32, Error> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn u16(&mut self) -> Result<u16, Error> {
        let bytes = self.take(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn rest(&self) -> usize {
        self.data.len().saturating_sub(self.at)
    }
}

/// Whether `path` names a file inside the worktree: no empty, `.` or
/// `..` component, and no `.git` in any letter case, so no entry leads
/// out of the worktree or into a git directory.
pub(crate) fn valid_path(path: &[u8]) -> bool {
    path.len() <= MAX_PATH
        && path.split(|&b| b == b'/').all(|part| {
            !part.is_empty() && part != b"." && part != b".." && !part.eq_ignore_ascii_case(b".git")
        })
}

/// The stat fields at the start of an entry.
fn stat(reader: &mut Reader<'_>) -> Result<(Stat, u32), Error> {
    let ctime = (reader.u32()?, reader.u32()?);
    let mtime = (reader.u32()?, reader.u32()?);
    let (dev, ino, mode) = (reader.u32()?, reader.u32()?, reader.u32()?);
    let (uid, gid, size) = (reader.u32()?, reader.u32()?, reader.u32()?);
    let stat = Stat {
        ctime,
        mtime,
        dev,
        ino,
        uid,
        gid,
        size,
    };
    Ok((stat, mode))
}

/// The path of an entry, `short` its length when below `0xfff`: else it
/// runs to the first NUL.
fn path(reader: &mut Reader<'_>, short: usize) -> Result<Vec<u8>, Error> {
    let len = if short < 0xfff {
        short
    } else {
        let rest = reader.data.get(reader.at..).unwrap_or_default();
        rest.iter().position(|&b| b == 0).ok_or(BAD)?
    };
    if len > MAX_PATH {
        return Err(Error::TooLarge("index path"));
    }
    Ok(reader.take(len)?.to_vec())
}

/// The entry at the reader, in an index of `version`.
fn entry(reader: &mut Reader<'_>, version: u32) -> Result<Entry, Error> {
    let start = reader.at;
    let (stat, mode) = stat(reader)?;
    let id: [u8; 20] = reader.take(20)?.try_into().map_err(|_| BAD)?;
    let flags = reader.u16()?;
    if flags & 0x4000 != 0 {
        if version < 3 {
            return Err(BAD);
        }
        if reader.u16()? != 0 {
            return Err(Error::Unsupported(
                "index entry marked skip-worktree or intent-to-add",
            ));
        }
    }
    if flags & 0x3000 != 0 {
        return Err(Error::Unsupported("unmerged index entry"));
    }
    let path = path(reader, usize::from(flags & 0xfff))?;
    let padded = ((reader.at - start) + 8) & !7;
    if reader
        .take(start + padded - reader.at)?
        .iter()
        .any(|&b| b != 0)
    {
        return Err(BAD);
    }
    if !matches!(mode, REGULAR | EXECUTABLE | SYMLINK | GITLINK) {
        return Err(Error::Unsupported("index entry mode"));
    }
    Ok(Entry {
        path,
        mode,
        id,
        stat,
    })
}

/// Skips the extensions after the entries; one git requires a reader to
/// know, named in lowercase as a split or sparse index's are, is
/// refused.
fn extensions(reader: &mut Reader<'_>) -> Result<(), Error> {
    while reader.rest() > 0 {
        let name = reader.take(4)?;
        if !name[0].is_ascii_uppercase() {
            return Err(Error::Unsupported("index extension"));
        }
        let len = reader.u32()?;
        reader.take(usize::try_from(len).map_err(|_| BAD)?)?;
    }
    Ok(())
}

/// The entries of the index whose bytes are `data`, in path order.
///
/// # Errors
///
/// [`Error::Corrupt`] for bytes that are not an index or whose checksum
/// fails, and for an entry out of order or naming an invalid path;
/// [`Error::Unsupported`] for what the module refuses;
/// [`Error::TooLarge`] for a path past [`MAX_PATH`]; [`Error::Deadline`]
/// once `deadline` passes, asked once an entry.
pub(crate) fn parse(data: &[u8], deadline: &dyn Deadline) -> Result<Vec<Entry>, Error> {
    let split = data
        .len()
        .checked_sub(20)
        .filter(|&at| at >= 12)
        .ok_or(BAD)?;
    let (body, sum) = data.split_at(split);
    let mut sha = Sha1::new();
    for chunk in body.chunks(CHECKSUM_CHUNK) {
        check(deadline)?;
        sha.update(chunk);
    }
    if sha.finish() != sum {
        return Err(Error::Corrupt("index checksum does not match"));
    }
    let mut reader = Reader { data: body, at: 0 };
    if reader.take(4)? != b"DIRC" {
        return Err(BAD);
    }
    let version = reader.u32()?;
    if !matches!(version, 2 | 3) {
        return Err(Error::Unsupported("index version"));
    }
    let count = reader.u32()?;
    let mut entries = Vec::new();
    for _ in 0..count {
        check(deadline)?;
        entries.push(entry(&mut reader, version)?);
    }
    extensions(&mut reader)?;
    check_paths(&entries)?;
    Ok(entries)
}

/// Refuses entries whose paths are invalid or out of order. It runs
/// after the extensions are read, so a split index, whose entries may
/// carry no name, is refused as one rather than called corrupt.
fn check_paths(entries: &[Entry]) -> Result<(), Error> {
    if !entries.iter().all(|entry| valid_path(&entry.path)) {
        return Err(BAD_PATH);
    }
    if entries.windows(2).any(|pair| pair[0].path >= pair[1].path) {
        return Err(BAD_ORDER);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
