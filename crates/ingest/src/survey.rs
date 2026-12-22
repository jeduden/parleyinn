//! The first pass over a transcript source, before anything of it is
//! recorded: it is read in windows of whole lines, checked to be UTF-8,
//! and asked for what the whole source holds (the harness account
//! identifiers, SEC-08, and each run's last line). Every later pass reads
//! the same bytes, window by window, and refuses any that differ, so no
//! line is recorded that the first pass did not see.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use record::digest::Digest;
use redaction::account::HarnessAccountIdentifiers;
use serde_json::Value;

use crate::IngestError;
use crate::read::{self, Window};
use crate::run::{Defaults, RunKey};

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
    /// Each window's digest, in order.
    digests: Vec<Digest>,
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
        for window in read::windows(path, 0, to, limit).map_err(failed)? {
            let window = window.map_err(failed)?;
            survey.digests.push(Digest::of(&[&window.bytes]));
            survey.len += window.bytes.len() as u64;
            let (offset, text) = survey.text(window)?;
            for line in read::lines_at(&text, offset) {
                survey.lines += 1;
                survey.identifiers.learn(line.text);
                let parsed: Value = serde_json::from_str(line.text).unwrap_or(Value::Null);
                survey
                    .last_of_run
                    .insert(defaults.key(&parsed), line.offset);
            }
        }

        Ok(survey)
    }

    /// The window's offset and text.
    fn text(&self, window: Window) -> Result<(u64, String), IngestError> {
        let text =
            String::from_utf8(window.bytes).map_err(|_| IngestError::NotUtf8(self.path.clone()))?;

        Ok((window.offset, text))
    }

    /// The same bytes again, a window at a time.
    ///
    /// # Errors
    ///
    /// Fails when the transcript cannot be opened; a window of it fails
    /// when it cannot be read, or is not what the survey read.
    pub(crate) fn windows(
        &self,
    ) -> Result<impl Iterator<Item = Result<(u64, String), IngestError>> + '_, IngestError> {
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

    /// The text of the window a later pass `read`, refused unless it is
    /// the one of `digest`.
    fn again(
        &self,
        read: Option<io::Result<Window>>,
        digest: &Digest,
    ) -> Result<(u64, String), IngestError> {
        let window = read.transpose().map_err(|source| IngestError::Read {
            path: self.path.clone(),
            source,
        })?;
        match window.filter(|w| Digest::of(&[&w.bytes]) == *digest) {
            Some(window) => self.text(window),
            None => Err(IngestError::Changed {
                path: self.path.clone(),
            }),
        }
    }

    /// The transcript's path.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests;
