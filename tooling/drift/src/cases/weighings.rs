//! The drifts the checks of how the review hands a generalist its
//! specialists' reports and keeps its weighing exist to catch (ENG-41,
//! I6): a range a line past the widest the review covers taken as
//! weighing the place it holds, so a partial weighing passes as whole;
//! a generalist told no report file, so it weighs reports it was never
//! pointed to; and a partial weighing stored, so the next review takes
//! it from the answer store.

use super::*;

/// The ENG-41 check `test`, of the `review_weighings` tests.
fn check(test: &str) -> Check {
    cargo_lib_test("engineering", &format!("review_weighings::tests::{test}"))
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        case(
            "review-run taking a range a line past the widest as weighing the place it holds",
            "ENG-41",
            Injection::replace(
                "tooling/review-run/src/outcome.rs",
                ".filter(|end| end.saturating_sub(start) < MAX_RANGE)",
                ".filter(|end| end.saturating_sub(start) <= MAX_RANGE)",
            ),
            check("the_checkout_s_review_run_reads_a_whole_weighing_and_decides_a_partial_one"),
            "a weighing naming its file in a range a line too long",
        ),
        case(
            "review-run telling a generalist no report file of its specialists",
            "ENG-41",
            Injection::replace(
                "tooling/review-run/src/run.rs",
                "seeded: plan.reports_of(name),",
                "seeded: Vec::new(),",
            ),
            check("the_checkout_s_review_run_points_its_generalist_to_report_files"),
            "review-code is not told to read lang-rust's report from",
        ),
        case(
            "review-run storing a partial weighing",
            "ENG-41",
            Injection::replace(
                "tooling/review-run/src/memo.rs",
                ".and_then(|()| partial(r, unit, &log, held));",
                ".and_then(|()| partial(r, unit, &log, held).or(Ok(())));",
            ),
            check("the_checkout_s_review_run_keeps_no_partial_weighing"),
            "review-code's partial weighing was stored as",
        ),
    ]
}
