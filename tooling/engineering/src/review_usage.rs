//! ENG-46: every review the workflow runs writes a token-usage report of
//! its agents' runs, whatever its end, and keeps it as an artifact. The
//! review job runs `scripts/review-usage.sh`, which runs `review-run
//! usage`, after the review with `always()` and before the scrub, which
//! covers `review/usage`; the script fails open, a report that could not
//! be written being a warning and a line in the job summary. The job
//! uploads `review/usage/`, `report.html` and `usage.json`, as
//! `review-usage-<pull request>` for 90 days, only once the scrub covered
//! it and succeeded, and the upload fails no review. `review-run usage`
//! writes both files from the run logs, one page with its style and
//! charts inline, with the previous review's report beside it when one
//! is given.

use std::path::Path;

use crate::Checkout;
use crate::review_previous::steps;
use crate::review_spend::listing_problems;
use crate::review_workflow::load;

/// The workflow the check reads.
pub const WORKFLOW: &str = ".github/workflows/review.yml";
/// The script that fetches the previous review's report.
const PREVIOUS_SCRIPT: &str = "scripts/review-previous-usage.sh";
/// The job that runs the agents.
const JOB: &str = "review";
/// The artifact name the report is kept under, as the upload step
/// writes it.
const UPLOAD_NAME: &str = "name: review-usage-${{ steps.pull_head.outputs.number }}";
/// What the usage step runs, the command and not a comment that names it.
const USAGE_RUN: &str = "-p review-run -- usage";
/// What the review step runs.
const REVIEW_RUN: &str = "-p review-run -- --workdir";

/// The text of the checkout's review job, the scripts its steps run
/// inlined.
///
/// # Errors
///
/// Fails when the workflow, or a script it runs, cannot be read, or it
/// has no review job.
pub fn review_job(checkout: &Checkout) -> Result<String, String> {
    let flow = load(checkout, WORKFLOW)?;
    flow.jobs
        .into_iter()
        .find(|j| j.name == JOB)
        .map(|j| j.text)
        .ok_or_else(|| format!("{WORKFLOW} has no job {JOB}"))
}

/// What is wrong with how the checkout's review writes and keeps its
/// token-usage report: its workflow, its scripts and `review-run usage`
/// run on logs of a review in `workdir`.
///
/// # Errors
///
/// Fails when the workflow, or a script it runs, cannot be read.
pub fn usage_problems(checkout: &Checkout, workdir: &Path) -> Result<Vec<String>, String> {
    let mut problems = workflow_problems(&review_job(checkout)?);
    problems.extend(report_problems(&workdir.join("report")));
    problems.extend(compare_problems(&workdir.join("compare")));
    problems.extend(scrubbed_problems(&workdir.join("scrub")));
    problems.extend(fail_open_problems(checkout, &workdir.join("open"))?);

    Ok(problems)
}

/// What is wrong with the review job's text `job`: how it writes the
/// report and how it keeps it.
#[must_use]
pub fn workflow_problems(job: &str) -> Vec<String> {
    let mut problems = run_problems(job);
    problems.extend(reuse_problems(job));
    problems.extend(keep_problems(job));

    problems
}

/// What is wrong with how the review job's text `job` writes the
/// report: the usage step must run after the review with `always()` and
/// before the scrub, run `review-run usage` and fail open, and the scrub
/// must cover `review/usage`.
#[must_use]
pub fn run_problems(job: &str) -> Vec<String> {
    let steps = steps(job);
    let at = |needle: &str| steps.iter().position(|s| s.contains(needle));
    let mut problems = Vec::new();
    let review = at(REVIEW_RUN);
    let scrub = at("review-eval -- scrub");
    match at(USAGE_RUN) {
        None => problems.push(format!(
            "no step writes the token-usage report with review-run usage ({USAGE_RUN})"
        )),
        Some(usage) => {
            problems.extend(usage_step_problems(steps[usage]));
            if review.is_none_or(|review| review > usage) {
                problems.push("the token-usage report is not written after the review".to_owned());
            }
            if scrub.is_none_or(|scrub| scrub < usage) {
                problems.push("the token-usage report is written after the scrub".to_owned());
            }
        }
    }
    if !steps
        .iter()
        .any(|s| s.contains("review-eval -- scrub") && scrubs_usage(s))
    {
        problems.push("the token-usage report is not scrubbed of the Claude token".to_owned());
    }

    problems
}

/// What is wrong with how the review job's text `job` treats a review it
/// reuses (ENG-37): the usage step must not run for it, since a reused
/// review runs no agent and has no logs to report (ENG-46).
#[must_use]
pub fn reuse_problems(job: &str) -> Vec<String> {
    let steps = steps(job);
    match steps.iter().find(|s| s.contains(USAGE_RUN)) {
        None => vec![format!(
            "no step writes the token-usage report with review-run usage ({USAGE_RUN})"
        )],
        Some(step) if !step.contains("steps.verdict.outputs.reused != 'true'") => vec![
            "the step that writes the token-usage report runs for a reused review, which runs no agent"
                .to_owned(),
        ],
        Some(_) => Vec::new(),
    }
}

/// What is wrong with how the review job's text `job` keeps the report:
/// the upload must follow the scrub, keep `review/usage/` as
/// `review-usage-<pull request>` for 90 days, only once the scrub
/// succeeded, and fail no review.
#[must_use]
pub fn keep_problems(job: &str) -> Vec<String> {
    let steps = steps(job);
    let scrub = steps
        .iter()
        .position(|s| s.contains("review-eval -- scrub"));
    let upload = steps
        .iter()
        .position(|s| s.contains("upload-artifact") && s.contains(UPLOAD_NAME));
    let Some(upload) = upload else {
        return vec![format!(
            "no step uploads the token-usage report as {UPLOAD_NAME:?}"
        )];
    };
    let mut problems = upload_problems(steps[upload]);
    if scrub.is_none_or(|scrub| scrub > upload) {
        problems.push("the token-usage report is uploaded before the scrub".to_owned());
    }

    problems
}

/// Whether the scrub `step` is given `review/usage` itself as a path,
/// the directory of both files, and not only `review/usage.json`.
fn scrubs_usage(step: &str) -> bool {
    let words: Vec<&str> = step.split_whitespace().collect();
    words
        .windows(2)
        .any(|pair| pair == ["--path", "review/usage"])
}

/// What is wrong with the `step` that writes the report: it must run
/// whatever the review's end and never fail the review, its script
/// taking no `set -e`, warning of a report it could not write and
/// ending in 0.
fn usage_step_problems(step: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for (needle, why) in [
        (
            "if: always() && ",
            "does not run whatever the review's end: it lacks if: always()",
        ),
        (
            "scripts/review-previous-usage.sh",
            "fetches no previous report to compare with",
        ),
        ("--previous", "gives review-run usage no previous report"),
        (
            "--credential \"$RUNNER_TEMP/claude-credential\"",
            "gives review-run usage no --credential, so its notes reach the job log unscrubbed of the Claude token (ENG-28)",
        ),
        ("timeout ", "puts no deadline on review-run usage (ENG-03)"),
        (
            "--previous-missing",
            "gives review-run usage no reason a previous report could not be fetched, to note on the page",
        ),
        (
            "set +e",
            "may fail the review: its script does not ignore a failed command",
        ),
        ("::warning::", "says nothing of a report it could not write"),
        (
            "GITHUB_STEP_SUMMARY",
            "leaves the job summary no line for a report it could not write",
        ),
        (
            "exit 0",
            "may fail the review: its script does not end in 0",
        ),
    ] {
        if !step.contains(needle) {
            problems.push(format!("the step that writes the token-usage report {why}"));
        }
    }
    if step.contains("set -e") || step.contains("pipefail") {
        problems.push(
            "the step that writes the token-usage report fails the review on a failed command"
                .to_owned(),
        );
    }

    problems
}

/// What is wrong with the `step` that uploads the report: it must run
/// whatever the review's end but only once the scrub covered the files
/// and succeeded, keep the directory of both files for 90 days, and
/// fail no review.
fn upload_problems(step: &str) -> Vec<String> {
    [
        ("if: always() && ", "runs only with the review it follows"),
        (
            "scrubbed == 'true'",
            "does not wait for the scrub to cover the files",
        ),
        (
            "steps.scrub.outcome == 'success'",
            "does not wait for the scrub to succeed",
        ),
        ("path: review/usage/", "keeps no directory of the report"),
        ("retention-days: 90", "does not keep the report for 90 days"),
        ("continue-on-error: true", "may fail the review"),
        (
            "overwrite: true",
            "keeps an earlier attempt's report on a rerun",
        ),
    ]
    .into_iter()
    .filter(|(needle, _)| !step.contains(needle))
    .map(|(_, why)| format!("the step that uploads the token-usage report {why}"))
    .collect()
}

/// What is wrong with the script that fetches the previous report: it
/// must pick it with `review-run previous select --of usage`, so main's
/// review workflow's artifacts alone, ask for them by name (ENG-37), and
/// never fail the review.
fn previous_problems(script: &str) -> Vec<String> {
    [
        (
            "previous select --of usage",
            "picks the previous report by the rule of main's review workflow's artifacts",
        ),
        ("set +e", "may fail the review on a failed command"),
        ("exit 0", "may fail the review: it does not end in 0"),
        ("::warning::", "says nothing of a report it could not fetch"),
        (
            "on api.github.com",
            "names no host in the warning of a call that failed (ENG-03)",
        ),
        (
            "missing.txt",
            "leaves no reason for the page's note when it fetches nothing",
        ),
        (
            "lookups_failed",
            "says nothing of a run look-up that failed",
        ),
    ]
    .into_iter()
    .filter(|(needle, _)| !script.contains(needle))
    .map(|(_, why)| format!("{PREVIOUS_SCRIPT} {why}"))
    .chain(script.lines().filter(|l| undeadlined(l)).map(|l| {
        format!(
            "{PREVIOUS_SCRIPT} gives a call to api.github.com no deadline (ENG-03): {}",
            l.trim()
        )
    }))
    .chain(listing_problems(script))
    .collect()
}

/// Whether `line` runs `gh api`, a call to api.github.com, with no
/// `timeout` before it.
fn undeadlined(line: &str) -> bool {
    let code = line.trim_start();
    !code.starts_with('#') && code.contains("gh api ") && !code.contains("timeout ")
}

mod report;

pub use report::{compare_problems, fail_open_problems, report_problems, scrubbed_problems};

#[cfg(test)]
mod tests;
