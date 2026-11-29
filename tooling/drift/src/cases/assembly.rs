//! The drifts the check of how the review assembles a specialist's
//! report exists to catch (ENG-40, I6): a revision kept beside the
//! finding it replaces, so the generalist weighs a finding the
//! specialist took back; a withdrawal of nothing that leaves no note,
//! so it passes unseen; and the lines that do not read past the tenth
//! of one report left uncounted, so they vanish from the review.

use super::*;

/// What every case runs: the ENG-40 check of each report `review-run`
/// assembles, one shape of its lines at a time.
fn check() -> Check {
    cargo_lib_test(
        "engineering",
        "review_assembly::tests::the_checkout_s_review_run_assembles_each_report_as_its_lines_say",
    )
}

pub(super) fn cases() -> Vec<Case> {
    vec![
        case(
            "the assembly keeping a finding beside the revision that replaces it",
            "ENG-40",
            Injection::replace(
                "tooling/review-gate/src/report.rs",
                "if !replace(&mut kept, (&r.path, r.line), finding.clone()) {",
                "if !replace(&mut kept, (\"\", 0), finding.clone()) {",
            ),
            check(),
            "revised: the report is ",
        ),
        case(
            "the assembly leaving no note of a withdrawal that removed nothing",
            "ENG-40",
            Injection::replace(
                "tooling/review-gate/src/report.rs",
                "if kept.len() == before {",
                "if kept.len() == before && w.line == usize::MAX {",
            ),
            check(),
            "is not listed in review/ignored.json",
        ),
        case(
            "the lines that do not read past the tenth of one report left uncounted",
            "ENG-40",
            Injection::replace(
                "tooling/review-run/src/outcome.rs",
                "let more = run.unreadable.len().saturating_sub(MOST_UNREADABLE);",
                "let more = run.unreadable.len().saturating_sub(usize::MAX);",
            ),
            check(),
            "past-tenth: the lines past the first 10 are not counted together",
        ),
    ]
}
