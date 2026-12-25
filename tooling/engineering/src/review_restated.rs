//! ENG-41: what the review's runner does once a generalist answered a
//! finding line it cannot read. The check runs `review-run` on work
//! directories with a stand-in for the `claude` command line whose
//! generalist answers a nit with its severity after its sentence, and
//! when asked once more: writes it in form, which must approve with the
//! nit kept at its place and what the question cost in the review's
//! spend; answers it as before, which must request changes naming the
//! line; or, having answered a blocking finding so, writes it as a nit,
//! which must request changes naming the line it answered first. In each
//! the generalist must be asked once, and never again.

use std::fs;
use std::path::Path;

use crate::Checkout;
use crate::review_refusals::GENERALIST;
use crate::review_weighings::{PLACE, WeighingHost, outcome_in, run_with};

/// A nit at [`PLACE`], but for its source, with its severity after its
/// sentence.
pub const SLIP: &str = "src/a.rs:1 — a hook panics — nit";
/// [`SLIP`] in its form.
pub const IN_FORM: &str = "src/a.rs:1 — nit — a hook panics";
/// [`SLIP`] of severity `blocking`.
pub const BLOCKING_SLIP: &str = "src/a.rs:1 — a hook panics — blocking";
/// What the three runs of a review whose generalist is asked once more
/// cost, in US dollars.
pub const SPENT: f64 = 0.03;

/// What is wrong with what `review-run` wrote in `workdir` for a
/// generalist that wrote [`SLIP`] in form when asked: a review that does
/// not approve, no nit at [`PLACE`], or a spend that leaves the question
/// out.
#[must_use]
pub fn taken_problems(workdir: &Path) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::APPROVE_VERDICT {
        problems.push(format!(
            "a nit written again in form is not read: the review is {}",
            outcome.verdict
        ));
    }
    let kept = outcome
        .findings
        .iter()
        .any(|f| format!("{}:{}", f.path, f.line) == PLACE && f.severity == review_gate::NIT);
    if !kept {
        problems.push(format!(
            "the nit {GENERALIST} wrote again in form is not kept at {PLACE}"
        ));
    }
    problems.extend(spend_problem(workdir));

    problems
}

/// What is wrong with the spend `review-run` kept in `workdir` for a
/// review whose generalist was asked once more: other than [`SPENT`], or
/// one that does not read; none when it counts the question.
pub(crate) fn spend_problem(workdir: &Path) -> Option<String> {
    let spent = fs::read_to_string(workdir.join(review_run::spend::SPEND))
        .map_err(|e| e.to_string())
        .and_then(|text| review_run::spend::check(&text));
    match spent {
        Ok(spent) if (spent - SPENT).abs() < 1e-9 => None,
        Ok(spent) => Some(format!(
            "the review's spend is {spent} USD, not {SPENT}: the question is not counted in it"
        )),
        Err(e) => Some(format!("the review's spend does not read: {e}")),
    }
}

/// What is wrong with the outcome `review-run` wrote in `workdir` for a
/// generalist whose `line` was not written again in form: a review that
/// does not request changes, or no blocking finding naming the line.
#[must_use]
pub fn standing_problems(workdir: &Path, line: &str) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::REQUEST_CHANGES_VERDICT {
        problems.push(format!(
            "`{line}`, not written again in form, does not request changes: {}",
            outcome.verdict
        ));
    }
    let named = outcome
        .findings
        .iter()
        .any(|f| f.severity == review_gate::BLOCKING && f.body.contains(line));
    if !named {
        problems.push(format!("no blocking finding names the line `{line}`"));
    }

    problems
}

/// What is wrong with how often the generalist ran, `runs` times: its
/// weighing, and the one question.
#[must_use]
pub fn asked_problems(runs: usize) -> Vec<String> {
    if runs == 2 {
        return Vec::new();
    }
    vec![format!(
        "review-run ran {GENERALIST} {runs} times, not twice: its weighing, and the one question"
    )]
}

/// Runs the reviews under `workdir`, prepared from `checkout`, and
/// returns what is wrong with what each did with the line its generalist
/// wrote again, or why a review could not run.
#[must_use]
pub fn review_run_asks_once_more(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    reviews(checkout, workdir).unwrap_or_else(|e| vec![e])
}

/// [`review_run_asks_once_more`]'s reviews: what is wrong with them.
///
/// # Errors
///
/// Fails naming why a review could not run.
fn reviews(checkout: &Checkout, workdir: &Path) -> Result<Vec<String>, String> {
    let mut problems = Vec::new();
    let mut review = |name: &str, line: &'static str, again: &'static str| {
        let dir = workdir.join(name);
        let host = WeighingHost::answering(line).asked_again(again);
        run_with(checkout, &dir, &host, &[])?;
        problems.extend(asked_problems(host.prompts(GENERALIST).len()));
        Ok::<_, String>(dir)
    };
    let taken = review("taken", SLIP, IN_FORM)?;
    let standing = review("standing", SLIP, SLIP)?;
    let lesser = review("lesser", BLOCKING_SLIP, IN_FORM)?;
    problems.extend(taken_problems(&taken));
    problems.extend(standing_problems(&standing, SLIP));
    problems.extend(standing_problems(&lesser, BLOCKING_SLIP));

    Ok(problems)
}

#[cfg(test)]
mod tests;
