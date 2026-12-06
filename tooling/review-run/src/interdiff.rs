//! A later round of a pull request's review reads what changed (ENG-46):
//! the review keeps, beside its tracked findings, a [`Round`], the head
//! it reviewed and a fingerprint of each file's diff, and the next
//! review compares its own diff with that record file by file. Files
//! whose fingerprint is unchanged are not dispatched and their open
//! findings are carried; the rest are. The choice between that
//! interdiff round and a full one is [`decide`], a function of the
//! record, the previous findings and the two diffs alone, no model and
//! no clock. A fingerprint holds a file's added and removed lines and
//! not its context, hunk places or index lines (`review-bundle`'s
//! `file_changes`), so a merge of main that does not alter a file
//! leaves it unchanged.
//!
//! An interdiff round never approves: the review runs the full round on
//! the head once an interdiff round leaves no open blocking finding
//! ([`follows_full`]), and the gate approves from a full round alone.

use std::collections::{BTreeMap, BTreeSet};

use review_bundle::diff::file_changes;
use review_gate::BLOCKING;
use serde::{Deserialize, Serialize};

use crate::findings::Tracked;
use crate::run_id::sha256;

/// Where, under the work directory, the review keeps its round.
pub const ROUND: &str = "review/round.json";

/// The head a review read and the fingerprint of each file's diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    /// The head commit reviewed.
    pub head: String,
    /// Each changed file's fingerprint, by its path.
    pub files: BTreeMap<String, String>,
}

impl Round {
    /// The round of `diff`, the pull request's diff against its own merge
    /// base, at `head`.
    #[must_use]
    pub fn of(head: &str, diff: &str) -> Self {
        Self {
            head: head.to_owned(),
            files: fingerprints(diff),
        }
    }

    /// Reads a round the previous review kept.
    ///
    /// # Errors
    ///
    /// Fails, naming why, when the text does not read as a round.
    pub fn parse(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| format!("malformed round: {e}"))
    }
}

/// The fingerprint of each file's change in `diff`, by path.
#[must_use]
pub fn fingerprints(diff: &str) -> BTreeMap<String, String> {
    file_changes(diff)
        .into_iter()
        .map(|(path, change)| (path, sha256(change.as_bytes())))
        .collect()
}

/// Why a round is full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// No previous review of the pull request, or none that kept a round.
    NoPrevious,
    /// The previous review left no open blocking finding.
    NoOpenBlocking,
    /// The previous head is not an ancestor of this head or equal to it.
    NotAncestor,
}

impl Why {
    /// The reason, as the job summary says it.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::NoPrevious => "no previous review kept a round",
            Self::NoOpenBlocking => "the previous review left no open blocking finding",
            Self::NotAncestor => "the previous head is not an ancestor of this head",
        }
    }
}

/// What a round dispatches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interdiff {
    /// The files whose fingerprint differs from the previous review's,
    /// one it no longer changes or newly changes among them.
    pub dispatch: BTreeSet<String>,
    /// The files whose fingerprint is unchanged, not dispatched.
    pub carried: BTreeSet<String>,
}

/// A round's mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Full(Why),
    Interdiff(Interdiff),
}

impl Mode {
    /// The line the job summary says: the mode and, for an interdiff
    /// round, each file not dispatched.
    #[must_use]
    pub fn summary(&self) -> String {
        match self {
            Self::Full(why) => format!("full round: {}", why.text()),
            Self::Interdiff(i) => {
                let skipped: Vec<&str> = i.carried.iter().map(String::as_str).collect();
                format!(
                    "interdiff round: {} file(s) dispatched, {} not dispatched: {}",
                    i.dispatch.len(),
                    skipped.len(),
                    if skipped.is_empty() {
                        "none".to_owned()
                    } else {
                        skipped.join(", ")
                    }
                )
            }
        }
    }
}

/// The mode of the review of a diff whose fingerprints are `now`, given
/// the previous review's `round`, its `findings` and whether its head is
/// an ancestor of this head or equal to it (`ancestor`).
#[must_use]
pub fn decide(
    round: Option<&Round>,
    findings: &[Tracked],
    ancestor: bool,
    now: &BTreeMap<String, String>,
) -> Mode {
    let Some(round) = round else {
        return Mode::Full(Why::NoPrevious);
    };
    if !ancestor {
        return Mode::Full(Why::NotAncestor);
    }
    if !findings.iter().any(|t| t.severity == BLOCKING) {
        return Mode::Full(Why::NoOpenBlocking);
    }
    let paths: BTreeSet<&String> = now.keys().chain(round.files.keys()).collect();
    let (carried, dispatch): (BTreeSet<String>, BTreeSet<String>) = paths
        .into_iter()
        .cloned()
        .partition(|p| now.get(p).is_some() && now.get(p) == round.files.get(p));

    Mode::Interdiff(Interdiff { dispatch, carried })
}

/// The previous review's open findings on the files an interdiff round
/// carries, as they stood.
#[must_use]
pub fn carried_findings<'a>(findings: &'a [Tracked], interdiff: &Interdiff) -> Vec<&'a Tracked> {
    findings
        .iter()
        .filter(|t| interdiff.carried.contains(&t.fid.path))
        .collect()
}

/// The previous review's open findings on the files an interdiff round
/// dispatches, which their specialists check again.
#[must_use]
pub fn rechecked_findings<'a>(findings: &'a [Tracked], interdiff: &Interdiff) -> Vec<&'a Tracked> {
    findings
        .iter()
        .filter(|t| interdiff.dispatch.contains(&t.fid.path))
        .collect()
}

/// Whether the review run goes on to a full round on this head: it ran
/// an interdiff round and that round left no open blocking finding, the
/// carried findings counted. A full round is followed by nothing.
#[must_use]
pub fn follows_full(mode: &Mode, open_blocking: usize) -> bool {
    matches!(mode, Mode::Interdiff(_)) && open_blocking == 0
}

/// Whether the review gate may approve from a round: a full one only.
#[must_use]
pub fn may_approve(mode: &Mode) -> bool {
    matches!(mode, Mode::Full(_))
}

#[cfg(test)]
mod tests;
