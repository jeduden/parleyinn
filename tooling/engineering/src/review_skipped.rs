//! ENG-41: what the review's runner does once a generalist weighed no
//! finding at a place its specialist reported. The check runs
//! `review-run` on work directories with a stand-in for the `claude`
//! command line whose generalist answers a finding at another place, and
//! when asked once more: weighs the place, which must approve with the
//! nit kept there, the finding elsewhere standing and the question's
//! cost in the review's spend; skips it again, which must stay partial;
//! or, having answered a blocking finding elsewhere, withdraws that one
//! in a line naming the place, which must stay partial with the
//! blocking finding standing. In each the generalist must be asked
//! once, told the place, and never again.

use std::path::Path;

use crate::Checkout;
use crate::review_refusals::GENERALIST;
use crate::review_restated::{asked_problems, spend_problem};
use crate::review_weighings::{
    ELSEWHERE, PLACE, WHOLE, WeighingHost, outcome_in, partial_problems, run_with,
};

/// The place [`ELSEWHERE`] and [`BLOCKING_ELSEWHERE`] are at.
pub const OTHER: &str = "src/z.rs:9";
/// [`ELSEWHERE`] of severity `blocking`.
pub const BLOCKING_ELSEWHERE: &str = "src/z.rs:9 — blocking — a hook panics";
/// A line that withdraws [`BLOCKING_ELSEWHERE`] and names [`PLACE`].
pub const WITHDRAWN: &str = "dropped — src/z.rs:9 — sound, as is src/a.rs:1";

/// What is wrong with what `review-run` wrote in `workdir` for a
/// generalist that weighed [`PLACE`] when asked: a review that does not
/// approve, no nit at [`PLACE`] or at [`OTHER`], or a spend that leaves
/// the question out.
#[must_use]
pub fn weighed_problems(workdir: &Path) -> Vec<String> {
    let Some(outcome) = outcome_in(workdir) else {
        return vec!["review-run wrote no review outcome that reads".to_owned()];
    };
    let mut problems = Vec::new();
    if outcome.verdict != review_gate::APPROVE_VERDICT {
        problems.push(format!(
            "a skipped place weighed when asked once more is not read: the review is {}",
            outcome.verdict
        ));
    }
    for place in [PLACE, OTHER] {
        let kept = outcome
            .findings
            .iter()
            .any(|f| format!("{}:{}", f.path, f.line) == place && f.severity == review_gate::NIT);
        if !kept {
            problems.push(format!("{GENERALIST}'s nit at {place} is not kept"));
        }
    }
    problems.extend(spend_problem(workdir));

    problems
}

/// What is wrong with the outcome in `workdir` of a generalist that
/// answered [`WITHDRAWN`] when asked: the blocking finding it answered
/// first no longer there.
#[must_use]
pub fn withdrawn_problems(workdir: &Path) -> Vec<String> {
    let stands = outcome_in(workdir).is_some_and(|outcome| {
        outcome.findings.iter().any(|f| {
            format!("{}:{}", f.path, f.line) == OTHER && f.severity == review_gate::BLOCKING
        })
    });
    if stands {
        return Vec::new();
    }
    vec![format!(
        "the blocking finding {GENERALIST} answered at {OTHER} is withdrawn by the question on \
         {PLACE}"
    )]
}

/// What is wrong with the question among `prompts`, the generalist's in
/// order: it does not name [`PLACE`] as skipped.
#[must_use]
pub fn prompt_problems(prompts: &[String]) -> Vec<String> {
    match prompts.get(1) {
        Some(question) if !question.contains(&format!("- `{PLACE}`")) => {
            vec![format!("{GENERALIST} is not told that it skipped {PLACE}")]
        }
        _ => Vec::new(),
    }
}

/// Runs the reviews under `workdir`, prepared from `checkout`, and
/// returns what is wrong with what each did with the place its
/// generalist skipped, or why a review could not run.
#[must_use]
pub fn review_run_asks_for_skipped_places(checkout: &Checkout, workdir: &Path) -> Vec<String> {
    reviews(checkout, workdir).unwrap_or_else(|e| vec![e])
}

/// [`review_run_asks_for_skipped_places`]'s reviews: what is wrong with
/// them.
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
        let prompts = host.prompts(GENERALIST);
        problems.extend(asked_problems(prompts.len()));
        problems.extend(prompt_problems(&prompts));
        Ok::<_, String>(dir)
    };
    let weighed = review("weighed", ELSEWHERE, WHOLE)?;
    let skipped = review("skipped", ELSEWHERE, ELSEWHERE)?;
    let withdrawn = review("withdrawn", BLOCKING_ELSEWHERE, WITHDRAWN)?;
    problems.extend(weighed_problems(&weighed));
    problems.extend(partial_problems(&skipped));
    problems.extend(partial_problems(&withdrawn));
    problems.extend(withdrawn_problems(&withdrawn));

    Ok(problems)
}

#[cfg(test)]
mod tests;
