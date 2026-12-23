//! What the store counts (I6): each pass not kept, each reuse refused,
//! each stop and each corrupt entry, one line of JSON each.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Digest, Error};

/// A reason the watch program found not to store a pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reason {
    TimedOut,
    Killed,
    NeededRetry,
    /// A test check that ran no test.
    RanNoTest,
    InputChanged,
    HandedOpenFile,
    LeftProcess,
    /// Another checkout was read, or a build folder shared with one.
    SharedCheckout,
    /// Tracking cannot be shown complete.
    TrackingIncomplete,
}

/// Why a pass was not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotKept {
    /// The check entry declares no reuse.
    Undeclared,
    /// The check is stopped.
    Stopped,
    /// The check failed.
    Failed,
    Watch(Reason),
    /// No restricted check of the input list passed.
    NoRestrictedPass,
    /// A remembered failure cannot be read.
    Corrupt,
}

/// Why no earlier pass answers a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    Undeclared,
    Stopped,
    /// No input list is kept for the check.
    NothingKept,
    /// Only the contents of files differ: run restricted.
    ContentsDiffer,
    /// A program, a name, a folder, the environment or the command
    /// differs, or a file came or went.
    FactsDiffer,
    /// A kept entry cannot be read.
    Corrupt,
}

/// How a check came to give a pass and a failure for the same facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stop {
    PassAfterFailure,
    FailureAfterPass,
    /// A tree holds the facts of a kept pass and of a failure.
    BothHold,
}

/// One thing the store counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    NotKept(NotKept),
    Refused(Refusal),
    Stopped(Stop),
    /// An entry of the store could not be read.
    Corrupt,
}

/// An event and the entry digest of the check it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counted {
    pub entry: Digest,
    pub event: Event,
}

/// Appends `counted` to the log at `path` in one write, so the lines of
/// two processes do not mix.
pub(crate) fn append(path: &Path, counted: &Counted) -> Result<(), Error> {
    let folder = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder).map_err(Error::at(folder))?;
    let mut line = serde_json::to_vec(counted)
        .map_err(io::Error::from)
        .map_err(Error::at(path))?;
    line.push(b'\n');
    OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .and_then(|mut log| log.write_all(&line))
        .map_err(Error::at(path))
}

/// The log's lines in order, `None` for one that does not parse.
pub(crate) fn read(path: &Path) -> Result<Vec<Option<Counted>>, Error> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text
            .lines()
            .map(|line| serde_json::from_str(line).ok())
            .collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(Error::at(path)(error)),
    }
}

#[cfg(test)]
mod tests;
