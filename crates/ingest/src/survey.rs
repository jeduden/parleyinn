//! The first pass over a transcript source, before anything of it is
//! recorded: it is read in windows of whole lines, checked to be UTF-8,
//! and asked for what the whole source holds (the harness account
//! identifiers, SEC-08, and each run's last line). Every later pass reads
//! the same bytes, piece by piece, and refuses any that differ, so no
//! line is recorded that the first pass did not see. A line longer than a
//! window is read a chunk at a time, and its structure from its skeleton
//! (SEC-05).

use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use record::digest::{Digest, Running};
use redaction::account::HarnessAccountIdentifiers;
use serde_json::Value;
use store::source::Zeroed;

use crate::IngestError;
use crate::read::{self, Line, Long, Piece};
use crate::run::{Defaults, RunKey};
use crate::skeleton::Skeleton;

/// How many bytes of a long line one read asks for.
const READ: usize = 64 << 10;

/// What the first pass found of a transcript source.
pub(crate) struct Survey {
    path: PathBuf,
    limit: usize,
    /// How many bytes it read.
    pub(crate) len: u64,
    /// How many lines ingest may consume of them.
    pub(crate) lines: u64,
    pub(crate) identifiers: HarnessAccountIdentifiers,
    /// The offset of each run's last line.
    pub(crate) last_of_run: BTreeMap<RunKey, u64>,
    /// Each piece's digest, in order.
    digests: Vec<Digest>,
}

/// A piece of a source as a later pass reads it: a window of whole lines,
/// or one line too long to hold.
pub(crate) struct Chunk {
    /// The byte offset it starts at.
    pub(crate) base: u64,
    body: Body,
}

enum Body {
    Held(String),
    Long { line: Long, skeleton: String },
}

impl Chunk {
    /// The byte offset just past it.
    pub(crate) fn end(&self) -> u64 {
        match &self.body {
            Body::Held(text) => self.base + text.len() as u64,
            Body::Long { line, .. } => self.base + line.length,
        }
    }

    /// The lines of it ingest may consume.
    pub(crate) fn lines(&self) -> Vec<Line<'_>> {
        match &self.body {
            Body::Held(text) => read::lines_at(text, self.base),
            // Its last line may still be being written, as a short one.
            Body::Long { line, skeleton } if line.terminated || !skeleton.is_empty() => {
                vec![Line {
                    text: skeleton,
                    offset: self.base,
                    end: self.end(),
                    long: Some(*line),
                }]
            }
            Body::Long { .. } => Vec::new(),
        }
    }

    /// Takes into `hash` its bytes from the offset `from` of the source
    /// at `path` to the offset `to`.
    ///
    /// # Errors
    ///
    /// Fails when a long line cannot be read again, or is not what it
    /// was.
    pub(crate) fn hash(
        &self,
        path: &Path,
        (from, to): (u64, u64),
        hash: &mut Zeroed<'_>,
    ) -> Result<(), IngestError> {
        let (from, to) = (from.max(self.base), to.min(self.end()));
        if from >= to {
            return Ok(());
        }
        match &self.body {
            Body::Held(text) => {
                let range = as_index(from - self.base)..as_index(to - self.base);
                hash.update(text.as_bytes().get(range).unwrap_or_default());
                Ok(())
            }
            Body::Long { line, .. } => hash_long(path, line, (from, to), hash),
        }
    }

    /// The newline after a line read without one, when `position` stands
    /// just before the one that ends this long line.
    pub(crate) fn newline_after(&self, position: u64) -> Option<&[u8]> {
        match &self.body {
            Body::Held(text) => text
                .as_bytes()
                .get(as_index(position.saturating_sub(self.base))..),
            Body::Long { line, .. } => {
                (line.terminated && position + 1 == self.end()).then_some(b"\n")
            }
        }
    }
}

/// A byte count as an index.
fn as_index(n: u64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// Refuses the long line `line` of the transcript at `path` unless it is
/// what it was.
pub(crate) fn unchanged(path: &Path, line: &Long) -> Result<(), IngestError> {
    hash_long(path, line, (0, 0), &mut Zeroed::new(&[]))
}

/// [`Chunk::hash`] of the long line `line`, the whole of which is read
/// again and refused unless it is what it was.
fn hash_long(
    path: &Path,
    line: &Long,
    (from, to): (u64, u64),
    hash: &mut Zeroed<'_>,
) -> Result<(), IngestError> {
    let failed = |source| IngestError::Read {
        path: path.to_path_buf(),
        source,
    };
    let mut source = read::range(path, line.offset, line.length).map_err(failed)?;
    let mut seen = Running::default();
    let mut buffer = vec![0; READ];
    let mut at = line.offset;
    loop {
        let n = source.read(&mut buffer).map_err(failed)?;
        if n == 0 {
            break;
        }
        seen.update(&buffer[..n]);
        let end = at + n as u64;
        let (start, stop) = (from.max(at), to.min(end));
        if start < stop {
            hash.update(&buffer[as_index(start - at)..as_index(stop - at)]);
        }
        at = end;
    }
    if seen.digest() == line.digest {
        Ok(())
    } else {
        Err(IngestError::Changed {
            path: path.to_path_buf(),
        })
    }
}

impl Survey {
    /// Surveys the first `to` bytes of the transcript at `path`, at most
    /// `limit` of them at a time.
    ///
    /// # Errors
    ///
    /// Fails when the transcript cannot be read or is not UTF-8.
    pub(crate) fn of(path: &Path, limit: usize, to: u64) -> Result<Self, IngestError> {
        let failed = |source| IngestError::Read {
            path: path.to_path_buf(),
            source,
        };
        let defaults = Defaults::of(path);
        let mut survey = Self {
            path: path.to_path_buf(),
            limit,
            len: 0,
            lines: 0,
            identifiers: HarnessAccountIdentifiers::default(),
            last_of_run: BTreeMap::new(),
            digests: Vec::new(),
        };
        for piece in read::windows(path, 0, to, limit).map_err(failed)? {
            let chunk = survey.chunk(piece.map_err(failed)?)?;
            survey.len = chunk.end();
            for line in chunk.lines() {
                survey.lines += 1;
                survey.identifiers.learn(line.text);
                let parsed: Value = serde_json::from_str(line.text).unwrap_or(Value::Null);
                survey
                    .last_of_run
                    .insert(defaults.key(&parsed), line.offset);
            }
            survey.digests.push(digest_of(&chunk));
        }

        Ok(survey)
    }

    /// `piece` read: a window's text, or a long line's skeleton, the
    /// bytes checked to be UTF-8 and, for a long line, to be those the
    /// piece was cut from.
    fn chunk(&self, piece: Piece) -> Result<Chunk, IngestError> {
        let not_utf8 = || IngestError::NotUtf8(self.path.clone());
        match piece {
            Piece::Lines(window) => Ok(Chunk {
                base: window.offset,
                body: Body::Held(String::from_utf8(window.bytes).map_err(|_| not_utf8())?),
            }),
            Piece::Long(line) => {
                let read = Skeleton::of(&self.path, &line).map_err(|source| IngestError::Read {
                    path: self.path.clone(),
                    source,
                })?;
                if read.digest != line.digest {
                    return Err(self.changed());
                }
                if !read.utf8 {
                    return Err(not_utf8());
                }
                Ok(Chunk {
                    base: line.offset,
                    body: Body::Long {
                        line,
                        skeleton: read.text,
                    },
                })
            }
        }
    }

    fn changed(&self) -> IngestError {
        IngestError::Changed {
            path: self.path.clone(),
        }
    }

    /// The same bytes again, a piece at a time.
    ///
    /// # Errors
    ///
    /// Fails when the transcript cannot be opened; a piece of it fails
    /// when it cannot be read, or is not what the survey read.
    pub(crate) fn windows(
        &self,
    ) -> Result<impl Iterator<Item = Result<Chunk, IngestError>> + '_, IngestError> {
        let failed = |source| IngestError::Read {
            path: self.path.clone(),
            source,
        };
        let mut read = read::windows(&self.path, 0, self.len, self.limit).map_err(failed)?;
        let mut digests = self.digests.iter();

        Ok(std::iter::from_fn(move || {
            let digest = digests.next()?;
            Some(self.again(read.next(), digest))
        }))
    }

    /// The piece a later pass `read`, refused unless it is the one of
    /// `digest`.
    fn again(
        &self,
        read: Option<io::Result<Piece>>,
        digest: &Digest,
    ) -> Result<Chunk, IngestError> {
        let piece = read.transpose().map_err(|source| IngestError::Read {
            path: self.path.clone(),
            source,
        })?;
        let same = |piece: &Piece| match piece {
            Piece::Lines(window) => Digest::of(&[&window.bytes]) == *digest,
            Piece::Long(line) => line.digest == *digest,
        };
        match piece.filter(same) {
            Some(piece) => self.chunk(piece),
            None => Err(self.changed()),
        }
    }

    /// The transcript's path.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

/// The digest of a chunk's bytes.
fn digest_of(chunk: &Chunk) -> Digest {
    match &chunk.body {
        Body::Held(text) => Digest::of(&[text.as_bytes()]),
        Body::Long { line, .. } => line.digest,
    }
}

#[cfg(test)]
mod tests;
