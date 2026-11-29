//! ENG-41, with ENG-40: a line the review keeps in no form in a
//! specialist's report is its generalist's to weigh as it states. The
//! check runs `review-run` on work directories with a stand-in for the
//! `claude` command line whose specialist states [`UNKNOWN_FINDING`], a
//! finding at [`PLACE`] citing an id no requirement or invariant has,
//! which the review keeps there in no form, and whose generalist
//! answers its weighing: once dropping it, which must approve with the
//! line counted in the summary and the generalist reviewed; once
//! weighing another place alone, which must leave its weighing partial,
//! naming [`PLACE`] in a blocking finding and the generalist as not
//! reviewed; and once keeping it as blocking, which must request
//! changes on that finding.

use std::path::Path;

use crate::Checkout;
use crate::review_refusals::{GENERALIST, UNKNOWN_FINDING};
use crate::review_weighings::{
    ELSEWHERE, PLACE, WeighingHost, gaps_in, outcome_in, partial_problems, run_with,
};

/// The weighing line, but for its source, that drops the line kept at
/// [`PLACE`].
pub const DROPS: &str = "src/a.rs:1 — dropped — it cites no requirement the change breaks";
/// The one that keeps it as blocking.
pub const KEEPS: &str = "src/a.rs:1 — blocking — a hook panics";

/// What the summary says of the one line kept in no form.
pub const COUNTED: &str =
    "Kept at its place in no form, for its generalist to weigh as it states: 1 line";

/// What is wrong with what `review-run` wrote in `workdir` for a
/// generalist that dropped the line kept at [`PLACE`]: a review that
/// does not approve, a summary that does not count the line, or the
/// generalist named not reviewed.
#[must_use]
pub fn dropped_problems(workdir: &Path) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::APPROVE_VERDICT {
        problems.push(format!(
            "a line kept in no form at {PLACE} that {GENERALIST} dropped blocks the review: {}",
            outcome.verdict
        ));
    }
    if !outcome.summary.contains(COUNTED) {
        problems.push(format!(
            "the summary does not count the line kept in no form at {PLACE}: {}",
            outcome.summary
        ));
    }
    match gaps_in(workdir) {
        Ok(gaps) if gaps.iter().any(|g| g.name == GENERALIST) => problems.push(format!(
            "{GENERALIST}, which dropped the line kept at {PLACE}, is named not reviewed"
        )),
        Ok(_) => {}
        Err(e) => problems.push(e),
    }

    problems
}

/// What is wrong with what `review-run` wrote in `workdir` for a
/// generalist that kept the line at [`PLACE`] as blocking: a review
/// that does not request changes, or no blocking finding at the place.
#[must_use]
pub fn kept_problems(workdir: &Path) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::REQUEST_CHANGES_VERDICT {
        problems.push(format!(
            "a line kept in no form at {PLACE} that {GENERALIST} kept as blocking does not \
             request changes: {}",
            outcome.verdict
        ));
    }
    let kept = outcome
        .findings
        .iter()
        .any(|f| format!("{}:{}", f.path, f.line) == PLACE && f.severity == review_gate::BLOCKING);
    if !kept {
        problems.push(format!(
            "the line kept in no form at {PLACE} is not the blocking finding {GENERALIST} kept"
        ));
    }

    problems
}

/// What is wrong with what `review-run` wrote in a work directory.
type Problems = fn(&Path) -> Vec<String>;

/// The weighings the check runs, each with its work directory's name
/// and what must hold of what `review-run` wrote.
const WEIGHINGS: [(&str, &str, Problems); 3] = [
    ("dropped", DROPS, dropped_problems),
    ("partial", ELSEWHERE, partial_problems),
    ("kept", KEEPS, kept_problems),
];

/// Runs a review per weighing under `workdir`, prepared from
/// `checkout`, and returns what is wrong with how each handed its
/// generalist the line kept in no form, or why a review could not run.
#[must_use]
pub fn review_run_hands_kept_lines(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for (name, weighs, check) in WEIGHINGS {
        let dir = workdir.join(name);
        let host = WeighingHost::answering(weighs).stating(UNKNOWN_FINDING);
        match run_with(checkout, &dir, &host, &[]) {
            Ok(()) => problems.extend(check(&dir).into_iter().map(|p| format!("{name}: {p}"))),
            Err(e) => problems.push(format!("{name}: {e}")),
        }
    }

    problems
}

#[cfg(test)]
mod tests;
