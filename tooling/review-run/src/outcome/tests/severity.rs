//! A generalist's line at a place it gives `dropped` or `none` as its
//! severity is read as the dropped line it states and counted; a
//! finding of any other severity is kept as blocking, the safe side. A
//! finding that gives its severity before its place is decided as one
//! that gives it after, and one whose place does not read blocks.

use super::*;

#[test]
fn a_dropped_line_off_its_form_weighs_its_place_and_is_counted() {
    let (runs, reports) = all_answered(
        "src/a.rs:3 — none — nothing to add: the unwrap is in a test — lang-rust\n\
         src/a.rs:3 — dropped — no bug there — test-engineer-unit\n\
         The code is sound.",
    );

    let d = decide(&plan(DISPATCH), &runs, &reports, &known());

    assert_eq!(d.outcome.verdict, "approve", "{:?}", d.outcome.findings);
    assert!(d.outcome.findings.is_empty());
    assert!(d.not_reviewed.is_empty());
    assert!(
        d.outcome.summary.contains(
            " Read off its form, as the dropped line it states: 2 lines of the generalists' \
             answers."
        ),
        "{}",
        d.outcome.summary
    );
}

#[test]
fn a_review_with_no_dropped_line_off_its_form_says_none() {
    let (runs, reports) = all_answered(
        "dropped — src/a.rs:3 — no bug there — lang-rust\n\
         none — nothing to add — review-code\n\
         The code is sound.",
    );

    let d = decide(&plan(DISPATCH), &runs, &reports, &known());

    assert_eq!(d.outcome.verdict, "approve");
    assert!(
        !d.outcome.summary.contains("dropped line it states"),
        "{}",
        d.outcome.summary
    );
}

#[test]
fn one_dropped_line_off_its_form_is_counted_as_one_line() {
    let (runs, reports) = all_answered(
        "src/a.rs:3 — None — sound — lang-rust\n\
         dropped — src/a.rs:3 — no bug there — test-engineer-unit\n\
         Sound.",
    );

    let d = decide(&plan(DISPATCH), &runs, &reports, &known());

    assert!(
        d.outcome.summary.contains(
            " Read off its form, as the dropped line it states: 1 line of the generalists' \
             answers."
        ),
        "{}",
        d.outcome.summary
    );
}

#[test]
fn a_finding_of_another_severity_is_kept_as_blocking_with_its_word() {
    let (runs, reports) = all_answered(
        "src/a.rs:3 — note — the test reads the real checkout — test-engineer-unit\n\
         dropped — src/a.rs:3 — no bug there — lang-rust\n\
         Sound.",
    );

    let d = decide(&plan(DISPATCH), &runs, &reports, &known());

    assert_eq!(d.outcome.verdict, "request_changes");
    assert_eq!(
        d.outcome.findings,
        [Finding {
            path: "src/a.rs".to_owned(),
            line: 3,
            severity: "blocking".to_owned(),
            body: "the test reads the real checkout — test-engineer-unit (reported as note)"
                .to_owned(),
        }]
    );
}

#[test]
fn kept_keeps_no_dropped_line_off_its_form() {
    let found = kept(
        "src/a.rs:3 — none — nothing to add — lang-rust\n\
         src/b.rs:4 — **None** — sound\n\
         src/c.rs:5 — dropped — no bug\n\
         src/d.rs:6 — nit — tidy — lang-rust",
    );

    let places: Vec<(&str, &str)> = found
        .iter()
        .map(|f| (f.path.as_str(), f.severity.as_str()))
        .collect();
    assert_eq!(places, [("src/d.rs", "nit")]);
}

#[test]
fn the_dropped_lines_off_their_form_are_counted_over_every_generalist() {
    let weighings: BTreeMap<String, String> = [
        (
            "review-code".to_owned(),
            "src/a.rs:3 — none — sound — lang-rust\nsrc/a.rs:4 — nit — tidy — lang-rust".to_owned(),
        ),
        (
            "review-security".to_owned(),
            "src/a.rs:3 — dropped — no bug — lang-rust\n\
             dropped — src/a.rs:5 — in form — lang-rust\n\
             none — nothing to add — review-security"
                .to_owned(),
        ),
    ]
    .into();

    assert_eq!(dropped_off_form(&weighings), 2);
    assert_eq!(dropped_off_form(&BTreeMap::new()), 0);
}

#[test]
fn a_finding_that_gives_its_severity_before_its_place_is_decided_as_one_that_gives_it_after() {
    for severity in ["blocking", "nit"] {
        let decided = |line: &str| {
            let (runs, reports) = all_answered(&format!("{line} — an unwrap — lang-rust\nDone."));
            decide(&plan(DISPATCH), &runs, &reports, &known()).outcome
        };

        let before = decided(&format!("{severity} — src/a.rs:3"));

        assert_eq!(before, decided(&format!("src/a.rs:3 — {severity}")));
        let approves = before.verdict == "approve";
        assert_eq!(approves, severity == "nit", "{before:?}");
    }
}

#[test]
fn a_finding_line_with_its_severity_first_and_no_line_number_blocks_beside_a_whole_weighing() {
    let (runs, reports) = all_answered(
        "src/a.rs:3 — nit — tidy — lang-rust\nblocking — src/a.rs — an unwrap — review-code\nDone.",
    );

    let d = decide(&plan(DISPATCH), &runs, &reports, &known());

    assert_eq!(d.outcome.verdict, "request_changes");
    assert!(
        d.outcome.findings.contains(&blocking(
            "review/",
            "review-code answered a finding line the review cannot read, so its weighing \
             cannot be read: blocking — src/a.rs — an unwrap — review-code"
                .to_owned()
        )),
        "{:?}",
        d.outcome.findings
    );
}

#[test]
fn the_lines_written_again_in_form_are_counted_in_the_summary() {
    let (mut runs, reports) = all_answered("src/a.rs:3 — nit — a long line — lang-rust\nDone.");
    let said = "Written again in form when asked once more: 1 line of the generalists' answers.";
    let d = decide(&plan(DISPATCH), &runs, &reports, &known());
    assert!(!d.outcome.summary.contains(said), "{}", d.outcome.summary);

    let run = runs.iter_mut().find(|r| r.name == "review-code").unwrap();
    run.restated = 1;
    run.weighed_late = 2;
    let d = decide(&plan(DISPATCH), &runs, &reports, &known());

    assert!(d.outcome.summary.contains(said), "{}", d.outcome.summary);
    let said = "Weighed at places first skipped when asked once more: 2 lines of the \
                generalists' answers.";
    assert!(d.outcome.summary.contains(said), "{}", d.outcome.summary);
}
