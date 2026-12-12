//! A later round of a pull request's review reads what changed (ENG-47):
//! the review keeps, beside its tracked findings, a [`Round`], the head
//! it reviewed and a digest of each file's diff, and the next
//! review compares its own diff with that record file by file. Files
//! whose digest is unchanged are not dispatched and their open
//! findings are carried; the rest are. The choice between that
//! interdiff round and a full one is [`decide`], a function of the
//! record, the previous findings and the two diffs alone, no model and
//! no clock. A digest holds a file's added and removed lines and
//! not its context, hunk places or index lines (`review-bundle`'s
//! `file_changes`), so a merge of main that does not alter a file
//! leaves it unchanged.
//!
//! An interdiff round never approves: the review runs the full round on
//! the head once an interdiff round leaves no open blocking finding
//! ([`follows_full`]), and the gate approves from a full round alone.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use review_bundle::diff::{file_changes, only, sections};
use review_bundle::dispatch::Dispatch;
use review_gate::{BLOCKING, Finding, REQUEST_CHANGES_VERDICT, ReviewOutcome};
use serde::{Deserialize, Serialize};

use crate::findings::identity::of_finding;
use crate::findings::{Tracked, Tracking};
use crate::plan::Plan;
use crate::run_id::sha256;

/// Where, under the work directory, the review keeps its round.
pub const ROUND: &str = "review/round.json";

/// The head a review read and the digest of each file's diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    /// The head commit reviewed.
    pub head: String,
    /// Each changed file's digest, by its path.
    pub files: BTreeMap<String, String>,
}

impl Round {
    /// The round of `diff`, the pull request's diff against its own merge
    /// base, at `head`.
    #[must_use]
    pub fn of(head: &str, diff: &str) -> Self {
        Self {
            head: head.to_owned(),
            files: digests(diff),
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

/// The digest of each file's change in `diff`, by path.
#[must_use]
pub fn digests(diff: &str) -> BTreeMap<String, String> {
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
    /// The previous round kept no digests, so no file is known
    /// to be unchanged.
    NoDigests,
    /// The previous head is not an ancestor of this head or equal to it.
    NotAncestor,
    /// The previous round's record did not read, or its head does not
    /// name a commit: it is named and counted, never taken for none.
    Unreadable,
    /// An interdiff round of this review run left no open blocking
    /// finding, so the run goes on to a full round of the head.
    AfterInterdiff,
    /// An interdiff round would dispatch no file, so nothing would be
    /// read again: a full round reads the whole diff instead.
    NothingDispatched,
}

impl Why {
    /// The reason, as the job summary says it.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::NoPrevious => "no previous review kept a round",
            Self::NoOpenBlocking => "the previous review left no open blocking finding",
            Self::NoDigests => "the previous review kept no digests",
            Self::NotAncestor => "the previous head is not an ancestor of this head",
            Self::Unreadable => "the previous review's round record did not read",
            Self::AfterInterdiff => "the interdiff round left no open blocking finding",
            Self::NothingDispatched => "an interdiff round would dispatch no file",
        }
    }
}

/// What a round dispatches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interdiff {
    /// The files whose digest differs from the previous review's,
    /// one it no longer changes or newly changes among them.
    pub dispatch: BTreeSet<String>,
    /// The files whose digest is unchanged, not dispatched.
    pub carried: BTreeSet<String>,
}

/// A round's mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Full(Why),
    Interdiff(Interdiff),
}

impl Mode {
    /// The mode's name, as the step outputs say it.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Full(_) => "full",
            Self::Interdiff(_) => "interdiff",
        }
    }

    /// The interdiff round's files, when this is one.
    #[must_use]
    pub fn interdiff(&self) -> Option<&Interdiff> {
        match self {
            Self::Interdiff(i) => Some(i),
            Self::Full(_) => None,
        }
    }

    /// The line the job summary says: the mode and, for an interdiff
    /// round, each file not dispatched, each quoted as the text a
    /// path is, so no name of a file reads as markup or as a line.
    #[must_use]
    pub fn summary(&self) -> String {
        match self {
            Self::Full(why) => format!("full round: {}", why.text()),
            Self::Interdiff(i) => {
                let skipped: Vec<String> = i.carried.iter().map(|p| format!("{p:?}")).collect();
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

/// The mode of the review of a diff whose digests are `now`, given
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
    if round.files.is_empty() {
        return Mode::Full(Why::NoDigests);
    }
    if !findings.iter().any(|t| t.severity == BLOCKING) {
        return Mode::Full(Why::NoOpenBlocking);
    }
    let paths: BTreeSet<&String> = now.keys().chain(round.files.keys()).collect();
    let (carried, dispatch): (BTreeSet<String>, BTreeSet<String>) = paths
        .into_iter()
        .cloned()
        .partition(|p| now.get(p).is_some() && now.get(p) == round.files.get(p));
    if dispatch.is_empty() {
        return Mode::Full(Why::NothingDispatched);
    }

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

/// The previous review's open findings on the files an interdiff round
/// carries, as the findings the outcome lists them: each as it stood,
/// marked [`CARRIED`].
#[must_use]
pub fn carried_as_findings(findings: &[Tracked], interdiff: &Interdiff) -> Vec<Finding> {
    carried_findings(findings, interdiff)
        .into_iter()
        .map(as_finding)
        .collect()
}

/// `t`, a finding that stood, as the outcome lists it, marked [`CARRIED`].
fn as_finding(t: &Tracked) -> Finding {
    Finding {
        path: t.fid.path.clone(),
        line: t.line,
        severity: t.severity.clone(),
        body: format!("{CARRIED} {}", t.body),
    }
}

/// Takes out of `findings`, the outcome's, each that a generalist kept
/// again, at a file an interdiff round carries, as the previous review's
/// open finding `previous` stood, same severity: the round carries that
/// one as it stood, so it is listed and tracked once (ENG-47).
pub fn unkeep_carried(findings: &mut Vec<Finding>, previous: &[Tracked], interdiff: &Interdiff) {
    let carried = carried_findings(previous, interdiff);
    findings.retain(|f| {
        let fid = of_finding(f);
        !carried
            .iter()
            .any(|t| t.fid == fid && t.severity == f.severity)
    });
}

/// How the body of a carried finding starts.
pub const CARRIED: &str = "carried:";

/// What an interdiff round's specialists are told beside their diff: the
/// previous review's open findings on its files, to check again; none
/// when it has none.
#[must_use]
pub fn recheck_note(findings: &[&Tracked]) -> String {
    if findings.is_empty() {
        return String::new();
    }
    let mut note = "\n## Open findings of the previous review to check again\n\n\
        Each is on a file of your diff, or on a file the pull request no longer \
        changes. Say whether it still holds.\n\n"
        .to_owned();
    for t in findings {
        let _ = writeln!(
            note,
            "- `{}:{}` ({}): {}",
            t.fid.path, t.line, t.severity, t.body
        );
    }

    note
}

/// The dispatch and the specialists' diffs of an interdiff round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Narrowed {
    /// The plan less every specialist with no dispatched file in its
    /// diff, and every generalist left with none of its specialists.
    pub plan: Plan,
    /// Each specialist's diff narrowed to the dispatched files' sections,
    /// by name; one with no diff given is not here.
    pub diffs: BTreeMap<String, String>,
}

/// `plan` narrowed to `interdiff`: each specialist whose diff in `diffs`
/// holds a dispatched file keeps those files' sections, whole, and the
/// others are not run. A specialist with no diff given stays, so a diff
/// that is missing is named by its run and never left out unseen (I6); a
/// generalist stays when it has no specialist or one that stays.
#[must_use]
pub fn narrow(plan: &Plan, diffs: &BTreeMap<String, String>, interdiff: &Interdiff) -> Narrowed {
    let mut narrowed: BTreeMap<String, String> = BTreeMap::new();
    let mut gone: BTreeSet<String> = BTreeSet::new();
    for name in plan.specialists() {
        let Some(text) = diffs.get(&name) else {
            continue;
        };
        let kept = only(text, &interdiff.dispatch);
        if sections(&kept).is_empty() {
            gone.insert(name);
        } else {
            narrowed.insert(name, kept);
        }
    }
    let dispatch: Dispatch = plan
        .dispatch
        .iter()
        .filter_map(|(generalist, specialists)| {
            let stays: BTreeSet<String> = specialists
                .iter()
                .filter(|s| !gone.contains(*s))
                .cloned()
                .collect();
            (specialists.is_empty() || !stays.is_empty()).then(|| (generalist.clone(), stays))
        })
        .collect();

    Narrowed {
        plan: Plan {
            dispatch,
            ..plan.clone()
        },
        diffs: narrowed,
    }
}

/// Carries the previous review's open findings on the files an interdiff
/// round did not dispatch, as they stood, into `tracking` and the
/// outcome, each marked carried, and makes the outcome request changes:
/// an interdiff round never approves (ENG-47).
pub fn carry(
    tracking: &mut Tracking,
    outcome: &mut ReviewOutcome,
    previous: &[Tracked],
    interdiff: &Interdiff,
) {
    // One a generalist kept again, as it stood, was taken out of the
    // outcome already; one it kept at another severity stands as kept now.
    let carried: Vec<&Tracked> = carried_findings(previous, interdiff)
        .into_iter()
        .filter(|t| !tracking.kept.iter().any(|k| k.fid == t.fid))
        .collect();
    tracking.resolved.retain(|t| !carried.contains(&t));
    outcome
        .findings
        .extend(carried.iter().map(|t| as_finding(t)));
    tracking.kept.extend(carried.into_iter().cloned());
    outcome.verdict = REQUEST_CHANGES_VERDICT.to_owned();
    outcome.interdiff = true;
    let said = Mode::Interdiff(interdiff.clone()).summary();
    outcome.summary.push_str(&format!(" This is an {said}."));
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
