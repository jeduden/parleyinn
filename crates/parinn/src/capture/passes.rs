//! The passes of live ingest over the transcripts it serves, as a tool
//! call waits for one (PRV-14). A line that carries a call's tool-use id
//! names a run, but while another transcript holds lines no pass has read,
//! one of them may carry that id too. So a call whose id was found asks
//! whether anything is left to read and, if so, for a pass at once.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How long each transcript is, none for one that is missing.
type Lengths = BTreeMap<PathBuf, Option<u64>>;

/// The length of each of the main runs' transcripts `mains` and of each
/// subagent's under them. A link is not followed: no transcript is read by
/// its length alone (SEC-18).
fn lengths(mains: &[PathBuf]) -> Lengths {
    let subagents = mains
        .iter()
        .filter_map(|main| fs::read_dir(ingest::run::subagents(main)).ok())
        .flat_map(|listing| listing.flatten().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|e| e == "jsonl"));

    mains
        .iter()
        .cloned()
        .chain(subagents)
        .map(|path| {
            let length = fs::symlink_metadata(&path).ok().map(|m| m.len());
            (path, length)
        })
        .collect()
}

#[derive(Debug, Default)]
struct State {
    /// The main runs' transcripts of the last pass begun.
    mains: Vec<PathBuf>,
    /// How long each transcript was as the last pass that read them all
    /// began.
    read: Lengths,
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

/// A pass begun: its number, and the lengths it found.
pub(super) struct Pass {
    number: u64,
    lengths: Lengths,
}

impl Passes {
    /// The state; each change to it is whole, so a panic elsewhere spoils
    /// none.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begins a pass over the transcripts of the main runs at `mains` and
    /// of their subagents, before it reads any.
    pub(super) fn begin(&self, mains: Vec<PathBuf>) -> Pass {
        let number = {
            let mut state = self.state();
            state.begun += 1;
            state.mains.clone_from(&mains);
            state.begun
        };

        Pass {
            number,
            lengths: lengths(&mains),
        }
    }

    /// Ends `pass`, which read every transcript to the length it found.
    pub(super) fn complete(&self, pass: Pass) {
        let mut state = self.state();
        state.complete = pass.number;
        state.read = pass.lengths;
    }

    /// Whether a transcript changed its length since the last complete pass
    /// began.
    pub(super) fn unread(&self) -> bool {
        let (mains, read) = {
            let state = self.state();
            (state.mains.clone(), state.read.clone())
        };

        lengths(&mains) != read
    }

    /// Asks for a pass at once; the number of the last one begun, which may
    /// have read past a line written since.
    pub(super) fn ask(&self) -> u64 {
        let mut state = self.state();
        state.asked = true;
        self.asked.notify_all();

        state.begun
    }

    /// Whether a pass begun after the pass `number` is complete.
    pub(super) fn read_since(&self, number: u64) -> bool {
        self.state().complete > number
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
