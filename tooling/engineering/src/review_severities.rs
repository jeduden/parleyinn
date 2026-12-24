//! ENG-41: how the review's runner reads the word a generalist's line
//! at a place gives. The check runs `review-run` on work directories
//! with a stand-in for the `claude` command line whose specialist states
//! one finding and whose generalist answers its weighing in its final
//! answer, as its instructions ask: once each with a line at the
//! finding's place that gives `none` and one that gives `dropped`,
//! which must approve with the line counted as the dropped line it
//! states and the generalist reviewed; and once, given an answer store,
//! with a finding there of severity `note`, which must request changes
//! on a blocking finding at the place that keeps the word, store the
//! specialist's answer and not the generalist's, so a second review
//! given the store takes the one and runs the generalist again. A second
//! check answers findings that give their severity before their place: a
//! `blocking` one, which must request changes at its place; a `nit`,
//! which must approve and be kept there; and, beside a whole weighing, one
//! whose place has no line number, which must be named in a blocking
//! finding.

use std::path::Path;

use crate::Checkout;
use crate::review_refusals::GENERALIST;
use crate::review_weighings::{
    PLACE, WeighingHost, gaps_in, outcome_in, reused_problems, run_with, stored_problems,
};

/// A line at [`PLACE`], but for its source, that gives `none`: it
/// keeps nothing there.
pub const NONE: &str = "src/a.rs:1 — none — nothing to add: the hook is sound";
/// A line at [`PLACE`], but for its source, that gives `dropped` in a
/// finding's form: it drops the finding there.
pub const DROPPED: &str = "src/a.rs:1 — dropped — the hook is sound";
/// A finding at [`PLACE`], but for its source, of severity `note`, a
/// word the review keeps as said for no finding.
pub const NOTE: &str = "src/a.rs:1 — note — a hook panics";

/// A finding at [`PLACE`], but for its source, that gives its severity,
/// `blocking`, before its place.
pub const BLOCKING_FIRST: &str = "blocking — src/a.rs:1 — a hook panics";
/// [`BLOCKING_FIRST`] of severity `nit`.
pub const NIT_FIRST: &str = "nit — src/a.rs:1 — a hook panics";
/// A line that weighs the finding at [`PLACE`], then, but for its
/// source, a finding line with its severity first and no line number.
pub const UNREAD_FIRST: &str =
    "src/a.rs:1 — nit — a hook panics\nblocking — src/b.rs — a panic stops the hook";

/// What the summary says of one dropped line off its form.
pub const COUNTED: &str =
    " Read off its form, as the dropped line it states: 1 line of the generalists' answers.";

/// What the store must not keep of a generalist that answered [`NOTE`].
pub const NOTED: &str = "answer holding a finding of severity note";

/// The lines at [`PLACE`] the check answers that drop the finding
/// there, each with the word it gives.
pub const DROPS: [(&str, &str); 2] = [("none", NONE), ("dropped", DROPPED)];

/// What is wrong with what `review-run` wrote in `workdir` for a
/// generalist that answered the line of [`DROPS`] that gives `word`: a
/// review that does not approve, a summary that does not count the
/// line, or the generalist named not reviewed.
#[must_use]
pub fn dropped_problems(workdir: &Path, word: &str) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::APPROVE_VERDICT {
        problems.push(format!(
            "a line at {PLACE} that gives {word} is not read as dropped: the review is {}",
            outcome.verdict
        ));
    }
    if !outcome.summary.contains(COUNTED) {
        problems.push(format!(
            "the summary does not count {GENERALIST}'s line at {PLACE} that gives {word}: {}",
            outcome.summary
        ));
    }
    match gaps_in(workdir) {
        Ok(gaps) if gaps.iter().any(|g| g.name == GENERALIST) => problems.push(format!(
            "{GENERALIST}, whose line at {PLACE} drops the finding, is named not reviewed"
        )),
        Ok(_) => {}
        Err(e) => problems.push(e),
    }

    problems
}

/// What is wrong with what `review-run` wrote in `workdir` for a
/// generalist that answered [`NOTE`]: a review that does not request
/// changes, or no blocking finding at [`PLACE`] that keeps the word.
#[must_use]
pub fn noted_problems(workdir: &Path) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::REQUEST_CHANGES_VERDICT {
        problems.push(format!(
            "a finding of severity note does not request changes: {}",
            outcome.verdict
        ));
    }
    let kept = outcome.findings.iter().any(|f| {
        format!("{}:{}", f.path, f.line) == PLACE
            && f.severity == review_gate::BLOCKING
            && f.body.ends_with("(reported as note)")
    });
    if !kept {
        problems.push(format!(
            "the finding of severity note {GENERALIST} answered at {PLACE} is not kept as \
             blocking with its word"
        ));
    }

    problems
}

/// Runs the reviews under `workdir`, prepared from `checkout`, and
/// returns what is wrong with how each read its generalist's severity
/// and what the answer store kept and gave the review after, or why a
/// review could not run.
#[must_use]
pub fn review_run_reads_severities(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    reviews(checkout, workdir).unwrap_or_else(|e| vec![e])
}

/// [`review_run_reads_severities`]'s reviews: what is wrong with them,
/// or why one could not run.
///
/// # Errors
///
/// Fails naming why a review could not run.
fn reviews(checkout: &Checkout, workdir: &Path) -> Result<Vec<String>, String> {
    let mut problems = Vec::new();
    for (word, line) in DROPS {
        let dir = workdir.join(word);
        run_with(checkout, &dir, &WeighingHost::answering(line), &[])?;
        problems.extend(dropped_problems(&dir, word));
    }
    let store = workdir.join("answers");
    let extra = [
        "--head-sha".to_owned(),
        crate::review_resume::HEAD.to_owned(),
        format!("--answers={}", store.display()),
    ];
    let noted = workdir.join("noted");
    run_with(checkout, &noted, &WeighingHost::answering(NOTE), &extra)?;
    problems.extend(noted_problems(&noted));
    problems.extend(stored_problems(&noted, &store, NOTED));
    let host = WeighingHost::answering(NOTE);
    run_with(checkout, &workdir.join("again"), &host, &extra)?;
    problems.extend(reused_problems(
        &host.prompts(crate::review_refusals::SPECIALIST),
        &host.prompts(GENERALIST),
        NOTED,
    ));

    Ok(problems)
}

/// What is wrong with the outcome `review-run` wrote in `workdir` for a
/// generalist that answered [`UNREAD_FIRST`]: a review that does not
/// request changes, or no blocking finding that names the line it cannot
/// read.
#[must_use]
pub fn unread_problems(workdir: &Path) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::REQUEST_CHANGES_VERDICT {
        problems.push(format!(
            "a finding line it cannot read does not request changes: {}",
            outcome.verdict
        ));
    }
    let line = UNREAD_FIRST.lines().last().unwrap_or_default();
    let named = outcome
        .findings
        .iter()
        .any(|f| f.severity == review_gate::BLOCKING && f.body.contains(line));
    if !named {
        problems.push(format!("no blocking finding names the line `{line}`"));
    }

    problems
}

/// What is wrong with the outcome `review-run` wrote in `workdir` for a
/// generalist that answered [`BLOCKING_FIRST`] or [`NIT_FIRST`]: a
/// review that is not `verdict`, or no finding of `severity` at
/// [`PLACE`].
#[must_use]
pub fn stated_problems(workdir: &Path, severity: &str, verdict: &str) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != verdict {
        problems.push(format!(
            "a {severity} finding that gives its severity first is not read: the review is {}, \
             not {verdict}",
            outcome.verdict
        ));
    }
    let kept = outcome
        .findings
        .iter()
        .any(|f| format!("{}:{}", f.path, f.line) == PLACE && f.severity == severity);
    if !kept {
        problems.push(format!(
            "the {severity} finding {GENERALIST} answered with its severity first is not kept at \
             {PLACE}"
        ));
    }

    problems
}

/// Runs a review under `workdir`, prepared from `checkout`, for each of
/// [`BLOCKING_FIRST`], [`NIT_FIRST`] and [`UNREAD_FIRST`], and returns
/// what is wrong with how it read the line that gives its severity
/// first, or why a review could not run.
#[must_use]
pub fn review_run_reads_severity_first(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    severity_first_reviews(checkout, workdir).unwrap_or_else(|e| vec![e])
}

/// [`review_run_reads_severity_first`]'s reviews: what is wrong with
/// them.
///
/// # Errors
///
/// Fails naming why a review could not run.
fn severity_first_reviews(checkout: &Checkout, workdir: &Path) -> Result<Vec<String>, String> {
    let review = |name: &str, line: &'static str| {
        let dir = workdir.join(name);
        run_with(checkout, &dir, &WeighingHost::answering(line), &[]).map(|()| dir)
    };
    let blocking = review("blocking", BLOCKING_FIRST)?;
    let nit = review("nit", NIT_FIRST)?;
    let unread = review("unread", UNREAD_FIRST)?;

    Ok([
        stated_problems(
            &blocking,
            review_gate::BLOCKING,
            review_gate::REQUEST_CHANGES_VERDICT,
        ),
        stated_problems(&nit, review_gate::NIT, review_gate::APPROVE_VERDICT),
        unread_problems(&unread),
    ]
    .concat())
}

#[cfg(test)]
mod tests;
