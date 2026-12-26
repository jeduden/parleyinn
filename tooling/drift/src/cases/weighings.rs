//! The drifts the checks of how the review hands a generalist its
//! specialists' reports and keeps its weighing exist to catch (ENG-41,
//! I6): a range a line past the widest the review covers taken as
//! weighing the place it holds, so a partial weighing passes as whole;
//! a generalist told no report file, so it weighs reports it was never
//! pointed to; a partial weighing stored, so the next review takes it
//! from the answer store; a generalist's line at a place that gives
//! none or dropped read as a finding, so a place it found sound blocks
//! the review; such a line read as dropped but not counted (I6); an
//! answer holding a finding of a severity other than blocking or nit
//! stored, so its block is taken again on every later review; and a
//! finding line that gives its severity before its place left out as
//! prose, read or not, so the review approves over it; and a generalist
//! never asked to write such a line in form, one that writes it as a
//! lesser finding taken at its word, and a question its pull request's
//! cost cap does not count; and a generalist never asked to weigh the
//! places it skipped, and one whose answer to that question withdraws a
//! finding that stands.

use super::*;

/// The ENG-41 check `test`, of the `review_weighings` tests.
fn check(test: &str) -> Check {
    cargo_lib_test("engineering", &format!("review_weighings::tests::{test}"))
}

/// The ENG-41 check of how the review reads the word a generalist's
/// line at a place gives.
fn severities() -> Check {
    cargo_lib_test(
        "engineering",
        "review_severities::tests::\
         the_checkout_s_review_run_reads_a_none_or_dropped_line_as_dropped_and_stores_no_note",
    )
}

/// The ENG-41 check of how the review reads a finding line that gives
/// its severity before its place.
fn severity_first() -> Check {
    cargo_lib_test(
        "engineering",
        "review_severities::tests::\
         the_checkout_s_review_run_reads_a_finding_that_gives_its_severity_first",
    )
}

/// The ENG-41 check of what the review does once a generalist answered a
/// finding line it cannot read.
fn restated() -> Check {
    cargo_lib_test(
        "engineering",
        "review_restated::tests::\
         the_checkout_s_review_run_asks_a_generalist_once_more_for_a_line_it_cannot_read",
    )
}

/// The ENG-41 check of what the review does once a generalist weighed no
/// finding at a place its specialist reported.
fn skipped() -> Check {
    cargo_lib_test(
        "engineering",
        "review_skipped::tests::\
         the_checkout_s_review_run_asks_a_generalist_once_more_for_the_places_it_skipped",
    )
}

pub(super) fn cases() -> Vec<Case> {
    let mut cases = weighing_cases();
    cases.extend(severity_first_cases());
    cases.extend(restated_cases());
    cases.extend(skipped_cases());

    cases
}

/// The drifts of which lines weigh a finding, what they give and what
/// the answer store keeps of them.
fn weighing_cases() -> Vec<Case> {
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
        case(
            "review-run reading a generalist's line at a place that gives none as a finding",
            "ENG-41",
            Injection::replace(
                "tooling/review-eval/src/report.rs",
                "finding(line).is_some_and(|f| f.severity == DROPPED || f.severity == NONE)",
                "finding(line).is_some_and(|f| f.severity == DROPPED)",
            ),
            severities(),
            "a line at src/a.rs:1 that gives none is not read as dropped",
        ),
        case(
            "review-run reading a generalist's line at a place that gives dropped in a finding's form as a finding",
            "ENG-41",
            Injection::replace(
                "tooling/review-eval/src/report.rs",
                "finding(line).is_some_and(|f| f.severity == DROPPED || f.severity == NONE)",
                "finding(line).is_some_and(|f| f.severity == NONE)",
            ),
            severities(),
            "a line at src/a.rs:1 that gives dropped is not read as dropped",
        ),
        case(
            "review-run leaving a generalist's dropped line off its form uncounted",
            "ENG-41",
            Injection::replace(
                "tooling/review-run/src/outcome.rs",
                "        .filter(|l| report::dropped_off_form(l))\n        .count()",
                "        .filter(|_| false)\n        .count()",
            ),
            severities(),
            "the summary does not count review-code's line at src/a.rs:1 that gives none",
        ),
        case(
            "review-run storing an answer holding a finding of another severity",
            "ENG-41",
            Injection::replace(
                "tooling/review-run/src/store.rs",
                ".find(|l| review_eval::report::other_severity(l))",
                ".find(|_| false)",
            ),
            severities(),
            "review-code's answer holding a finding of severity note was stored as",
        ),
    ]
}

/// The drifts of the reading of a finding line that gives its severity
/// before its place.
fn severity_first_cases() -> Vec<Case> {
    vec![
        case(
            "review-run not reading a finding that gives its severity before its place",
            "ENG-41",
            Injection::replace(
                "tooling/review-eval/src/report.rs",
                "= if word_first(line) {",
                "= if false && word_first(line) {",
            ),
            severity_first(),
            "a nit finding that gives its severity first is not read",
        ),
        case(
            "review-run leaving out a finding line it cannot read that gives its severity first",
            "ENG-41",
            Injection::replace(
                "tooling/review-eval/src/report.rs",
                "(gives_severity(first) && !unmarked(second)",
                "(false && gives_severity(first) && !unmarked(second)",
            ),
            severity_first(),
            "a finding line it cannot read does not request changes",
        ),
    ]
}

/// The drifts of the one question a generalist is asked once more.
fn restated_cases() -> Vec<Case> {
    vec![
        case(
            "review-run not asking a generalist once more for a line it cannot read",
            "ENG-41",
            Injection::replace(
                "tooling/review-run/src/restate.rs",
                "    if lines.is_empty() {",
                "    if !lines.is_empty() {",
            ),
            restated(),
            "a nit written again in form is not read",
        ),
        case(
            "review-run taking a blocking finding written again as a nit",
            "ENG-41",
            Injection::replace(
                "tooling/review-run/src/restate.rs",
                "    finding.severity == severity(line) && (",
                "    (",
            ),
            restated(),
            "not written again in form, does not request changes",
        ),
        case(
            "review-run leaving the question out of the pull request's cost cap",
            "ENG-41",
            Injection::replace(
                "tooling/review-run/src/restate.rs",
                "    let cost = billed(&log, held.held());",
                "    let cost = 0.0 * billed(&log, held.held());",
            ),
            restated(),
            "the question is not counted in it",
        ),
    ]
}

/// The drifts of the one question a generalist is asked about the
/// places it skipped.
fn skipped_cases() -> Vec<Case> {
    vec![
        case(
            "review-run not asking a generalist once more for the places it skipped",
            "ENG-41",
            Injection::replace(
                "tooling/review-run/src/skipped.rs",
                "    if places.is_empty() || ",
                "    if !places.is_empty() || ",
            ),
            skipped(),
            "a skipped place weighed when asked once more is not read",
        ),
        case(
            "review-run letting the question on skipped places withdraw a finding that stands",
            "ENG-41",
            Injection::replace(
                "tooling/review-run/src/skipped.rs",
                "            let at = format!(\"{path}:{number} — {NIT} — here\");",
                "            let at = format!(\"{path}:{number} — {NIT} — {line}\");",
            ),
            skipped(),
            "is withdrawn by the question on src/a.rs:1",
        ),
    ]
}
