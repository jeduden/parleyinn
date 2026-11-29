//! A specialist's line the review could not read, kept in its report at
//! the place it names in no form, is its generalist's to weigh (ENG-40,
//! ENG-41): a weighing that answers it nowhere is partial, one that
//! drops it approves, and one that keeps it blocks as it weighs it.

use super::*;

/// The report of a specialist that stated a finding at `src/a.rs:3` and
/// a line in no form at `src/c.rs:7`, as the review keeps it.
fn kept_report(name: &str) -> String {
    format!(
        "src/a.rs:3 — if not addressed: x breaks — ENG-02\n\
         src/c.rs:7 — in no form: src/c.rs:7 — stated only from the diff: the call is \
         unchecked\n\n{}\n",
        outcome_line(name)
    )
}

/// Every specialist of [`DISPATCH`] answered, `lang-rust` with the
/// report of [`kept_report`], and the generalist answered `answer`.
fn with_kept(answer: &str) -> (Vec<AgentRun>, BTreeMap<String, String>) {
    let (runs, mut reports) = all_answered(answer);
    reports.insert("lang-rust".to_owned(), kept_report("lang-rust"));
    (runs, reports)
}

#[test]
fn a_line_kept_in_no_form_that_its_generalist_weighs_nowhere_makes_the_weighing_partial() {
    let (runs, reports) = with_kept("src/a.rs:3 — nit — a long line — lang-rust\nDone.");

    let d = decide(&plan(DISPATCH), &runs, &reports, &known());

    assert_eq!(d.outcome.verdict, "request_changes");
    assert!(
        d.outcome.findings.iter().any(|f| f.body.contains(
            "review-code weighed no finding at src/c.rs:7, which its specialists reported, so \
             its weighing is partial"
        )),
        "{:?}",
        d.outcome.findings
    );
    assert_eq!(
        d.not_reviewed,
        vec![gap(
            "review-code",
            "generalist",
            None,
            "unread: it weighed no finding at src/c.rs:7"
        )]
    );
}

#[test]
fn a_line_kept_in_no_form_that_its_generalist_drops_blocks_nothing() {
    let (runs, reports) = with_kept(
        "src/a.rs:3 — nit — a long line — lang-rust\n\
         dropped — src/c.rs:7 — the call is checked a line above — lang-rust\n\
         Done.",
    );

    let d = decide(&plan(DISPATCH), &runs, &reports, &known());

    assert_eq!(d.outcome.verdict, "approve", "{:?}", d.outcome.findings);
    assert!(d.not_reviewed.is_empty(), "{:?}", d.not_reviewed);
}

#[test]
fn a_line_kept_in_no_form_that_its_generalist_keeps_blocks_as_it_weighs_it() {
    let (runs, reports) = with_kept(
        "src/a.rs:3 — nit — a long line — lang-rust\n\
         src/c.rs:7 — blocking — the call is unchecked, so its failure goes uncounted — \
         lang-rust\n\
         Done.",
    );

    let d = decide(&plan(DISPATCH), &runs, &reports, &known());

    assert_eq!(d.outcome.verdict, "request_changes");
    assert!(
        d.outcome
            .findings
            .iter()
            .any(|f| f.path == "src/c.rs" && f.line == 7 && f.severity == BLOCKING),
        "{:?}",
        d.outcome.findings
    );
    assert!(d.not_reviewed.is_empty(), "{:?}", d.not_reviewed);
}

#[test]
fn the_places_a_generalist_is_told_to_answer_hold_a_line_kept_in_no_form() {
    let report = kept_report("lang-rust");

    assert_eq!(places([report.as_str()]), ["src/a.rs:3", "src/c.rs:7"]);
    assert_eq!(
        missed([report.as_str()], "src/a.rs:3 — nit — x — lang-rust"),
        ["src/c.rs:7"]
    );
}
