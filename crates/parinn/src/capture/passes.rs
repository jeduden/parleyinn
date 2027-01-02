//! The passes of live ingest over the transcripts it serves, as a tool
//! call waits for one (PRV-14). A line that carries a call's tool-use id
//! names a run, but while another transcript holds lines no pass has read,
//! one of them may carry that id too. So a call whose id was found asks
//! whether anything is left to read and, if so, for a pass at once.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

/// A transcript's length and when it was last written, which a rewrite to
/// the same length changes too. Only compared for equality, and by no
/// derived artifact (I10).
type Stamp = (u64, Option<SystemTime>);

/// Each transcript's stamp, none for one that is missing and for a
/// directory of subagents' transcripts that cannot be listed.
type Stamps = BTreeMap<PathBuf, Option<Stamp>>;

/// The transcripts in `directory`, a main run's directory of subagents'
/// transcripts: none where it is missing, as no subagent ran yet.
///
/// # Errors
///
/// Fails when the directory, or an entry of it, cannot be listed.
pub(super) fn subagent_transcripts(directory: &Path) -> io::Result<Vec<PathBuf>> {
    let listing = match fs::read_dir(directory) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        listing => listing?,
    };
    let paths: Vec<PathBuf> = listing
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<_>>()?;
    let transcript = |path: &PathBuf| path.extension().is_some_and(|e| e == "jsonl");

    Ok(paths.into_iter().filter(transcript).collect())
}

/// The stamp of each of the main runs' transcripts `mains` and of each
/// subagent's under them. No transcript's link is followed. Only names,
/// lengths and times are looked at, of the directory ingest lists too: it
/// resolves each path before it reads one (SEC-18).
fn stamps(mains: &[PathBuf]) -> Stamps {
    let mut found = Stamps::new();
    for main in mains {
        found.insert(main.clone(), stamp(main));
        let directory = ingest::run::subagents(main);
        match subagent_transcripts(&directory) {
            Ok(paths) => found.extend(paths.into_iter().map(|path| {
                let stamp = stamp(&path);
                (path, stamp)
            })),
            // The pass that lists it audits this.
            Err(_) => {
                found.insert(directory, None);
            }
        }
    }

    found
}

fn stamp(path: &Path) -> Option<Stamp> {
    let found = fs::symlink_metadata(path).ok()?;

    Some((found.len(), found.modified().ok()))
}

#[derive(Debug, Default)]
struct State {
    /// The main runs' transcripts live ingest serves.
    mains: Vec<PathBuf>,
    /// Each transcript's stamp as the last pass that read them all began.
    read: Stamps,
    /// The number of the last pass begun, and of the last that read every
    /// transcript.
    begun: u64,
    complete: u64,
    /// Whether a call asked for a pass since the last rest.
    asked: bool,
}

/// What live ingest and the calls that wait for it share of its passes.
#[derive(Debug, Default)]
pub(super) struct Passes {
    state: Mutex<State>,
    asked: Condvar,
}

/// A pass begun: its number, and the stamps it found.
pub(super) struct Pass {
    number: u64,
    stamps: Stamps,
}

impl Passes {
    /// The state; each change to it is whole, so a panic elsewhere spoils
    /// none.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Serves the main runs whose transcripts are at `mains`, and their
    /// subagents: until a pass read them, they are unread.
    pub(super) fn serve(&self, mains: Vec<PathBuf>) {
        self.state().mains = mains;
    }

    /// Begins a pass over the transcripts served, before it reads any.
    pub(super) fn begin(&self) -> Pass {
        let (number, mains) = {
            let mut state = self.state();
            state.begun += 1;
            (state.begun, state.mains.clone())
        };

        Pass {
            number,
            stamps: stamps(&mains),
        }
    }

    /// Ends `pass`, which read every transcript as it found it, or further.
    pub(super) fn complete(&self, pass: Pass) {
        let mut state = self.state();
        state.complete = pass.number;
        state.read = pass.stamps;
    }

    /// Whether a transcript was written since the last complete pass began.
    pub(super) fn unread(&self) -> bool {
        let (mains, read) = {
            let state = self.state();
            (state.mains.clone(), state.read.clone())
        };

        stamps(&mains) != read
    }

    /// Asks for a pass at once; the number of the last one begun, which may
    /// have read past a line written since.
    pub(super) fn ask(&self) -> u64 {
        let mut state = self.state();
        state.asked = true;
        self.asked.notify_all();

        state.begun
    }

    /// The number of the last complete pass.
    pub(super) fn complete_to(&self) -> u64 {
        self.state().complete
    }

    /// Rests for `at_most`, or until a call asks for a pass.
    pub(super) fn rest(&self, at_most: Duration) {
        let (mut state, _) = self
            .asked
            .wait_timeout_while(self.state(), at_most, |state| !state.asked)
            .unwrap_or_else(PoisonError::into_inner);
        state.asked = false;
    }
}

#[cfg(test)]
mod tests;
