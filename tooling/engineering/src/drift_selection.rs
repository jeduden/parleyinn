//! ENG-27: CI injects every drift on a push to main and, on a pull
//! request, at least those whose files the change touches. The `drift-plan` job
//! selects the cases and sizes the matrix, the `drift` job injects
//! them, and both name a base to select against on a pull request
//! alone. A run that injects every case saves the build each shard
//! restores: without it a shard builds from nothing, and one that
//! overruns its limit leaves its last cases uninjected.

use crate::Checkout;
use crate::ci_gates::CI;
use crate::review_workflow::{Job, Workflow, parse};

/// The job that selects the cases and sizes the matrix.
pub const PLAN_JOB: &str = "drift-plan";

/// The job that injects them.
pub const DRIFT_JOB: &str = "drift";

/// The only value CI gives the base of a selection: the merge commit's
/// first parent on a pull request, none otherwise, which injects every
/// case.
pub const SINCE: &str = "DRIFT_SINCE: ${{ github.event_name == 'pull_request' && 'HEAD^1' || '' }}";

/// The lines the plan job holds.
pub const PLAN_LINES: [&str; 5] = [
    SINCE,
    "fetch-depth: 2",
    "shards: ${{ steps.plan.outputs.shards }}",
    "full: ${{ steps.plan.outputs.full }}",
    "run: cargo run --locked --quiet -p drift --bin drift-plan >> \"$GITHUB_OUTPUT\"",
];

/// The lines the drift job holds.
pub const DRIFT_LINES: [&str; 5] = [
    SINCE,
    "fetch-depth: 2",
    "needs: drift-plan",
    "shard: ${{ fromJSON(needs.drift-plan.outputs.shards) }}",
    "DRIFT_SAVE: ${{ needs.drift-plan.outputs.full == 'true' && strategy.job-index == 0 }}",
];

/// The `on:` lines of a run on every push to main.
const PUSH: &str = "  push:\n    branches: [main]\n";

/// Each way the CI workflow of the checkout could leave a drift
/// uninjected.
///
/// # Errors
///
/// Fails when the workflow cannot be read.
pub fn check(checkout: &Checkout) -> Result<Vec<String>, String> {
    let body = checkout.read_raw(CI)?;
    let workflow = parse(&body);
    let mut problems = Vec::new();
    if !workflow.on.contains(PUSH) {
        problems.push(format!("{CI} does not run on a push to main"));
    }
    problems.extend(narrowed(&body));
    problems.extend(job_lines(&workflow, PLAN_JOB, &PLAN_LINES));
    problems.extend(job_lines(&workflow, DRIFT_JOB, &DRIFT_LINES));
    problems.extend(unrequired(&workflow));
    Ok(problems)
}

/// Lines that would narrow a run of a push.
fn narrowed(body: &str) -> Vec<String> {
    body.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            if l.contains("DRIFT_SINCE") && l != SINCE {
                Some(format!(
                    "{CI} sets DRIFT_SINCE on more than a pull request: {l}"
                ))
            } else {
                l.contains("DRIFT_TOUCHING")
                    .then(|| format!("{CI} narrows the drift suite with DRIFT_TOUCHING: {l}"))
            }
        })
        .collect()
}

fn job<'a>(workflow: &'a Workflow, name: &str) -> Option<&'a Job> {
    workflow.jobs.iter().find(|j| j.name == name)
}

/// The job `name` must hold every one of `lines` and run always.
fn job_lines(workflow: &Workflow, name: &str, lines: &[&str]) -> Vec<String> {
    let Some(job) = job(workflow, name) else {
        return vec![format!("no job {name} in {CI}")];
    };
    let held: Vec<&str> = job
        .text
        .lines()
        .map(|l| l.trim().trim_start_matches("- "))
        .collect();
    let mut problems: Vec<String> = lines
        .iter()
        .filter(|want| !held.contains(*want))
        .map(|want| format!("{CI} job {name} lacks {want:?}"))
        .collect();
    if job.text.lines().any(|l| l.starts_with("    if:")) {
        problems.push(format!("{CI} job {name} may be skipped"));
    }
    problems
}

/// The `ci` job must need the plan job, so a plan that failed fails CI.
fn unrequired(workflow: &Workflow) -> Option<String> {
    let needed = job(workflow, "ci").is_some_and(|ci| {
        ci.text
            .lines()
            .filter_map(|l| l.trim().strip_prefix("needs: ["))
            .any(|list| {
                list.trim_end_matches(']')
                    .split(',')
                    .any(|n| n.trim() == PLAN_JOB)
            })
    });
    (!needed).then(|| format!("{CI}: the ci job does not need {PLAN_JOB}"))
}

#[cfg(test)]
mod tests;
