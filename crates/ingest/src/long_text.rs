//! A long line redacted (SEC-05, SEC-08): read from the transcript a
//! chunk at a time and written, redacted, to a spool file, from which its
//! event is appended. The spool is a file in the store's directory,
//! readable only by its owner and removed from it as soon as it is open,
//! so none outlasts the ingest, and it only ever holds redacted text.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use record::id::AddressRange;
use record::recall_result::{Keys, Pieces};
use redaction::stream::{Chunking, StreamError};
use redaction::{Redacted, Redactor};
use store::search_index::INDEXING_CAP;

use crate::IngestError;
use crate::read::{self, Long};
use crate::skeleton::{Skeleton, comparable};
use crate::stable::Stable;

/// The bytes of the redacted text an event carries beside its spool: the
/// indexing cap, and a character past it, so the index cuts it where it
/// would cut the whole.
const HEAD: usize = INDEXING_CAP + 4;

/// How many bytes of the spool one read asks for.
const READ: usize = 64 << 10;

/// How many of the events a long line names are remembered as held.
const ASKED: usize = 1 << 12;

/// A long line's redacted text.
pub(crate) struct LongText {
    spool: File,
}

impl LongText {
    /// The line `long` of the transcript at `path`, redacted by
    /// `redactor` into a spool in `dir`, and the head of what was
    /// written with what redaction found.
    ///
    /// # Errors
    ///
    /// Fails when the line cannot be read again, is not what it was, or
    /// the spool cannot be written.
    pub(crate) fn redact(
        path: &Path,
        dir: &Path,
        long: &Long,
        redactor: &Redactor,
    ) -> Result<(Self, Redacted), IngestError> {
        let failed = |source| IngestError::Read {
            path: path.to_path_buf(),
            source,
        };
        let range = read::range(path, long.offset, long.text_length()).map_err(failed)?;
        // However often redaction reads the line, it reads the same bytes,
        // and they are the line surveyed.
        let mut source = Stable::new(range, long.text_length());
        let mut file = spool(dir).map_err(IngestError::Spool)?;
        let changed = || IngestError::Changed {
            path: path.to_path_buf(),
        };
        let found = redactor.redact_stream(&mut source, &mut file, Chunking::default());
        let found = found.map_err(|e| unread(path, source.changed(), e))?;
        if !source.is(long.terminated, long.digest) {
            return Err(changed());
        }
        let mut text = Self { spool: file };
        let head = text.head().map_err(IngestError::Spool)?;
        let redacted = Redacted {
            text: head,
            rules: found.rules,
            limited: found.limited,
        };

        Ok((text, redacted))
    }

    /// The first [`HEAD`] bytes, cut at a character boundary.
    fn head(&mut self) -> io::Result<String> {
        self.spool.seek(SeekFrom::Start(0))?;
        let mut bytes = Vec::new();
        (&mut self.spool)
            .take(HEAD as u64)
            .read_to_end(&mut bytes)?;
        if let Err(e) = std::str::from_utf8(&bytes) {
            bytes.truncate(e.valid_up_to());
        }

        String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    /// What it is compared by.
    pub(crate) fn comparable(&mut self) -> Result<String, IngestError> {
        self.spool
            .seek(SeekFrom::Start(0))
            .and_then(|_| Skeleton::read(&mut self.spool))
            .map(|s| comparable(&s))
            .map_err(IngestError::Spool)
    }

    /// Whether an envelope in it names events of which `erased` says a
    /// purge erased any, or is escaped too deep to tell what it names, so
    /// that it may hold a copy (SEC-31).
    ///
    /// # Errors
    ///
    /// Fails when the spool cannot be read or `erased` does.
    pub(crate) fn names_any(
        &mut self,
        erased: &dyn Fn(&BTreeSet<AddressRange>) -> Result<bool, IngestError>,
    ) -> Result<bool, IngestError> {
        let mut keys = Keys::default();
        if !self.any_piece(&mut |piece| Ok(keys.end_in(piece)))? {
            return Ok(false);
        }
        let (mut pieces, mut held) = (Pieces::default(), BTreeSet::new());

        self.any_piece(&mut |piece| {
            let named = pieces.take(piece);
            // One held is asked for once, and a line may name any number,
            // so only so many are remembered.
            let asked: BTreeSet<AddressRange> = named.difference(&held).copied().collect();
            if held.len() > ASKED {
                held.clear();
            }
            held.extend(&asked);

            Ok(pieces.too_deep() || erased(&asked)?)
        })
    }

    /// Whether `is` holds of a piece of it, each taken in order until one
    /// does.
    fn any_piece(
        &mut self,
        is: &mut dyn FnMut(&[u8]) -> Result<bool, IngestError>,
    ) -> Result<bool, IngestError> {
        let mut buffer = vec![0; READ];
        self.spool
            .seek(SeekFrom::Start(0))
            .map_err(IngestError::Spool)?;
        loop {
            let n = self.spool.read(&mut buffer).map_err(IngestError::Spool)?;
            if n == 0 || is(&buffer[..n])? {
                return Ok(n > 0);
            }
        }
    }

    /// The spool, to append from.
    pub(crate) fn file(&mut self) -> &mut File {
        &mut self.spool
    }
}

/// Why the line of the transcript at `path` was not redacted: it
/// `changed` while it was read, which fails that read, or the read or the
/// spool failed with `e`.
fn unread(path: &Path, changed: bool, e: StreamError) -> IngestError {
    let path = path.to_path_buf();
    match e {
        _ if changed => IngestError::Changed { path },
        StreamError::Read(source) => IngestError::Read { path, source },
        StreamError::Write(e) => IngestError::Spool(e),
    }
}

/// How many names a spool tries before giving up.
const NAMES: u32 = 1000;

/// A new file in `dir`, readable only by its owner, whose name is gone.
fn spool(dir: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    for n in 0..NAMES {
        let path = dir.join(format!(".spool-{}-{n}", std::process::id()));
        match options.open(&path) {
            Ok(file) => {
                fs::remove_file(&path)?;
                return Ok(file);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }

    Err(io::Error::from(io::ErrorKind::AlreadyExists))
}

#[cfg(test)]
mod tests;
