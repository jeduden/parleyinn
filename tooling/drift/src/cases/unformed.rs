//! The drifts the checks of a line the review keeps in no form exist to
//! catch (ENG-40, ENG-41, ENG-32, I6): a specialist's line that does
//! not read yet names a place listed but left out of its report, so its
//! generalist never weighs it; such a line named on its own as one
//! naming no place, so it blocks the review it is in; a line its
//! specialist wrote in the form the review keeps one in taken as one
//! the review kept, so it goes unlisted and uncounted; a kept line no
//! longer read as one, or read as a finding of its specialist, so the
//! gate refuses the report review-run wrote; a kept line counted as one
//! set aside as no finding (I6); a weighing that answers a kept line
//! nowhere taken as whole; and the grader crediting a kept line with a
//! finding its case wants, passing one at a place its case forbids a
//! finding, or leaving it off the run's slips.

use super::*;

/// The ENG-41 check of how the review hands a generalist each line it
/// keeps in no form.
fn handed() -> Check {
    cargo_lib_test(
        "engineering",
        "review_unformed::tests::\
         the_checkout_s_review_run_hands_its_generalist_a_line_it_keeps_in_no_form",
    )
}

/// The ENG-32 grader test `test`, of the tests of a line kept in no
/// form.
fn graded(test: &str) -> Check {
    cargo_lib_test("review-eval", &format!("grade::tests::unformed::{test}"))
}

/// The reader's file that keeps a line in no form at its place.
const STATED: &str = "tooling/review-gate/src/report/stated.rs";
/// The grader's.
const GRADE: &str = "tooling/review-eval/src/grade.rs";

pub(super) fn cases() -> Vec<Case> {
    let mut cases = kept_cases();
    cases.extend(weighed_cases());
    cases.extend(graded_cases());
    cases
}

/// The drifts of a line the review keeps in no form in its report: left
/// out, named on its own, or read back as no line or as a finding.
fn kept_cases() -> Vec<Case> {
    vec![
        case(
            "the review listing a line in no form at a place but leaving it out of its report",
            "ENG-40",
            Injection::replace(
                STATED,
                "out.clean.push_str(&no_form(&path, at, &text));",
                "let _ = no_form(&path, at, &text);",
            ),
            handed(),
            "partial: a partial weighing does not request changes",
        ),
        case(
            "the review naming a line in no form at a place on its own, as one naming no place",
            "ENG-40",
            Injection::replace(
                STATED,
                "match stated_at(raw) {",
                "match stated_at(raw).filter(|_| false) {",
            ),
            handed(),
            "dropped: a line kept in no form at src/a.rs:1 that review-code dropped blocks the review",
        ),
        case(
            "the review taking a line its specialist wrote in no form as one the review kept",
            "ENG-40",
            Injection::replace(
                STATED,
                "Line::Malformed | Line::Unformed(_) => return Some(form_problem(text, number)),",
                "Line::Malformed => return Some(form_problem(text, number)),",
            ),
            cargo_lib_test(
                "review-gate",
                "report::stated::tests::\
                 a_line_its_specialist_wrote_in_no_form_is_kept_in_no_form_listed_and_counted",
            ),
            "a_line_its_specialist_wrote_in_no_form_is_kept_in_no_form_listed_and_counted",
        ),
        case(
            "the gate reading a line kept in no form as a line that does not read",
            "ENG-40",
            Injection::replace(
                "tooling/review-gate/src/report.rs",
                "if let Some(said) = strip_word(second, NO_FORM) {",
                "if let Some(said) = strip_word(second, NO_FORM).filter(|_| false) {",
            ),
            cargo_lib_test(
                "review-gate",
                "report::unformed::tests::a_kept_line_reads_as_its_place_and_the_line_it_states",
            ),
            "a_kept_line_reads_as_its_place_and_the_line_it_states",
        ),
        case(
            "the gate reading a line kept in no form as a finding of its specialist",
            "ENG-40",
            Injection::replace(
                "tooling/review-gate/src/report.rs",
                "Line::Prose | Line::Withdrawn(_) | Line::Unformed(_) => {}",
                "Line::Prose | Line::Withdrawn(_) => {}\n            Line::Unformed(_) => held = true,",
            ),
            cargo_lib_test(
                "review-gate",
                "report::unformed::tests::a_kept_line_holds_no_finding_of_its_specialist",
            ),
            "a_kept_line_holds_no_finding_of_its_specialist",
        ),
    ]
}

/// The drifts of how review-run counts a kept line and holds its
/// generalist to weigh it.
fn weighed_cases() -> Vec<Case> {
    vec![
        case(
            "review-run counting a line kept in no form as one set aside as no finding",
            "ENG-40",
            Injection::replace(
                "tooling/review-run/src/reading.rs",
                "let no_form = lines.iter().filter(|line| line.no_form()).count();",
                "let no_form = lines.iter().filter(|_| false).count();",
            ),
            handed(),
            "dropped: the summary does not count the line kept in no form at src/a.rs:1",
        ),
        case(
            "review-run leaving uncounted a line kept in no form beside the finding it keeps",
            "ENG-40",
            Injection::replace(
                "tooling/review-run/src/reading.rs",
                "let no_form = lines.iter().filter(|line| line.no_form()).count();",
                "let no_form = lines.iter().filter(|_| false).count();",
            ),
            cargo_lib_test(
                "engineering",
                "review_refusals::tests::\
                 the_checkout_s_review_run_keeps_an_unknown_id_in_no_form_and_names_an_unread_line",
            ),
            "the summary does not count lang-rust's finding citing ENG-999",
        ),
        case(
            "review-run taking a weighing that answers a line kept in no form nowhere as whole",
            "ENG-41",
            Injection::replace(
                "tooling/review-run/src/outcome.rs",
                "Line::Unformed(u) => Some((&u.path, u.line)),",
                "Line::Unformed(_) => None,",
            ),
            handed(),
            "partial: no blocking finding names src/a.rs:1, which review-code weighed nowhere",
        ),
    ]
}

/// The drifts of the grader's reading of a kept line (ENG-32).
fn graded_cases() -> Vec<Case> {
    vec![
        case(
            "the grader crediting a line kept in no form with a finding its case wants",
            "ENG-32",
            Injection::replace(
                GRADE,
                "if !lines().any(|l| !unformed(l) && line_matches(l, wanted, kind, files)) {",
                "if !lines().any(|l| line_matches(l, wanted, kind, files)) {",
            ),
            graded("a_finding_stated_only_in_no_form_is_no_finding_a_case_wants"),
            "a_finding_stated_only_in_no_form_is_no_finding_a_case_wants",
        ),
        case(
            "the grader passing a line kept in no form where its case forbids a finding",
            "ENG-32",
            Injection::replace(
                GRADE,
                "if let Some(line) = lines().find(|l| line_matches(l, forbidden, kind, files)) {",
                "if let Some(line) = lines().find(|l| !unformed(l) && line_matches(l, forbidden, kind, files)) {",
            ),
            graded("a_line_kept_in_no_form_where_a_case_forbids_a_finding_fails_its_run"),
            "a_line_kept_in_no_form_where_a_case_forbids_a_finding_fails_its_run",
        ),
        case(
            "the grader leaving a line kept in no form off its run's slips",
            "ENG-32",
            Injection::replace(
                GRADE,
                "graded.slips.extend(split.ignored.iter().map(aside_slip));",
                "graded.slips.extend(split.ignored.iter().filter(|l| l.reason != Reason::NoForm).map(aside_slip));",
            ),
            graded("a_line_kept_in_no_form_slips_and_the_rest_is_graded"),
            "a_line_kept_in_no_form_slips_and_the_rest_is_graded",
        ),
    ]
}
