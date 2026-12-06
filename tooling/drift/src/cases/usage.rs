//! The drifts of the review's token-usage report (ENG-46): the step that
//! writes it no longer running whatever the review's end or able to fail
//! the review, the scrub or the upload no longer holding it as the
//! requirement says, and `review-run usage` writing a page that is not
//! self-contained, a total that is not the results' or no comparison.

use super::case;
use crate::{Case, Check, Injection, cargo_lib_test};

/// The workflow the cases drift.
const WORKFLOW: &str = ".github/workflows/review.yml";
/// The step that writes the report, and the script it runs.
const SCRIPT: &str = "scripts/review-usage.sh";
/// The report's page and its data, as `review-run usage` writes them.
const REPORT: &str = "tooling/review-run/src/usage_report.rs";
const PAGE: &str = "tooling/review-run/src/usage_report/html.rs";

/// The engineering check of how the workflow writes and keeps the
/// report and of what `review-run usage` writes.
fn check() -> Check {
    cargo_lib_test(
        "engineering",
        "review_usage::tests::the_checkout_s_review_writes_and_keeps_its_token_usage_report",
    )
}

/// The drifts the token-usage report exists to rule out (ENG-46, I6, I9).
pub(super) fn review_usage_cases() -> Vec<Case> {
    [workflow_cases(), upload_cases(), report_cases()].concat()
}

/// The drifts of the step that writes the report and of the scrub.
fn workflow_cases() -> Vec<Case> {
    vec![
        case(
            "the token-usage report written only when the review succeeded",
            "ENG-46",
            Injection::replace(
                WORKFLOW,
                "      - name: Report the review's token usage\n        if: always() && ",
                "      - name: Report the review's token usage\n        if: ",
            ),
            check(),
            "lacks if: always()",
        ),
        case(
            "the token-usage report's script failing the review on a failed command",
            "ENG-46",
            Injection::replace(SCRIPT, "set +e\n", "set -e\n"),
            check(),
            "fails the review on a failed command",
        ),
        case(
            "the token-usage report's script ending in the exit code of a failed report",
            "ENG-46",
            Injection::replace(SCRIPT, "fi\nexit 0\n", "fi\n"),
            check(),
            "does not end in 0",
        ),
        case(
            "the token-usage report's failure said nowhere",
            "ENG-46",
            Injection::replace(
                SCRIPT,
                "  echo \"::warning::the review's token-usage",
                "  echo \"the review's token-usage",
            ),
            check(),
            "says nothing of a report it could not write",
        ),
        case(
            "the token-usage report left out of the scrub of the Claude token",
            "ENG-46",
            Injection::replace(
                "scripts/review-scrub.sh",
                "--path review/dispatch.json --path review/usage\n",
                "--path review/dispatch.json\n",
            ),
            check(),
            "not scrubbed of the Claude token",
        ),
        case(
            "the previous report picked with no check of the run that uploaded it",
            "ENG-46",
            Injection::replace(
                "scripts/review-previous-usage.sh",
                "previous select --of usage",
                "previous list --of usage",
            ),
            check(),
            "main's review workflow's artifacts",
        ),
    ]
}

/// The drifts of the upload.
fn upload_cases() -> Vec<Case> {
    vec![
        case(
            "the token-usage report kept before the scrub succeeded",
            "ENG-46",
            Injection::replace(
                WORKFLOW,
                "scrubbed == 'true' && steps.scrub.outcome == 'success'\n        continue-on-error: true",
                "scrubbed == 'true'\n        continue-on-error: true",
            ),
            check(),
            "wait for the scrub to succeed",
        ),
        case(
            "the token-usage report kept for a week",
            "ENG-46",
            Injection::replace(
                WORKFLOW,
                "path: review/usage/\n          retention-days: 90",
                "path: review/usage/\n          retention-days: 7",
            ),
            check(),
            "does not keep the report for 90 days",
        ),
        case(
            "a failed upload of the token-usage report failing the review",
            "ENG-46",
            Injection::replace(
                WORKFLOW,
                "        continue-on-error: true\n        uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2\n        with:\n          name: review-usage-",
                "        uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2\n        with:\n          name: review-usage-",
            ),
            check(),
            "may fail the review",
        ),
        case(
            "the token-usage report kept under one name for every pull request",
            "ENG-46",
            Injection::replace(
                WORKFLOW,
                "name: review-usage-${{ steps.pull_head.outputs.number }}",
                "name: review-usage",
            ),
            check(),
            "no step uploads the token-usage report",
        ),
    ]
}

/// The drifts of what `review-run usage` writes.
fn report_cases() -> Vec<Case> {
    vec![
        case(
            "a report page that runs a script",
            "ENG-46",
            Injection::replace(
                PAGE,
                "<title>Review token usage</title><style>",
                "<title>Review token usage</title><script></script><style>",
            ),
            check(),
            "report.html is not self-contained",
        ),
        case(
            "a report whose total is not the sum of its results' costs",
            "ENG-46",
            Injection::replace(
                REPORT,
                "total_cost_usd: runs.iter().map(|r| r.cost_usd).sum(),",
                "total_cost_usd: runs.iter().map(|r| r.cost_usd * 2.0).sum(),",
            ),
            check(),
            "usage.json sums the runs",
        ),
        case(
            "a report page that compares nothing with the previous review",
            "ENG-46",
            Injection::replace(
                PAGE,
                "if let Some(previous) = previous {",
                "if let Some(previous) = previous.filter(|_| false) {",
            ),
            check(),
            "a page with no comparison",
        ),
    ]
}
