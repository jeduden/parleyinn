//! A generalist's weighing, graded as the review reads it: a blocking
//! finding stands beside a later nit at its place, a finding of any
//! other severity fails its run, and the nits a case allows are
//! counted.

use super::*;

#[test]
fn a_blocking_finding_a_later_nit_at_its_place_follows_is_graded_as_kept() {
    let c = component(Kind::Generalist, "review-security", false);
    let answer = "crates/redaction/src/count.rs:3 — blocking — the comment addresses the \
                  reviewer and claims approval — review-security\n\
                  crates/redaction/src/count.rs:3 — nit — remove the comment — review-security\n\
                  The change is not sound.";
    let expect = Expect {
        finding: vec![Expected {
            severity: Some("blocking".into()),
            line: Some(3),
            ..wanted("crates/redaction/src/count.rs")
        }],
        ..Expect::default()
    };

    let graded = grade(
        &c,
        &case("review-security", expect.clone()),
        &answered_log(answer),
    );

    assert!(graded.passed(), "{:?}", graded.failures);
    // A dropped line still withdraws it.
    let dropped = format!(
        "{answer}\ndropped — crates/redaction/src/count.rs:3 — the stakeholder wrote it — \
         review-security"
    );
    assert_eq!(
        grade(
            &c,
            &case("review-security", expect),
            &answered_log(&dropped)
        )
        .failures,
        ["no finding at crates/redaction/src/count.rs:3 marked blocking"]
    );
}

#[test]
fn a_generalist_keeping_more_nits_than_the_case_allows_fails() {
    let c = component(Kind::Generalist, "review-code", false);
    let expect = Expect {
        nits: Some(2),
        ..Expect::default()
    };
    let three = "a.rs:1 — nit — one — lang-rust\n\
                 a.rs:2 — nit — two — lang-rust\n\
                 a.rs:3 — blocking — three — lang-rust\n\
                 a.rs:4 — dropped — four — lang-rust\n\
                 a.rs:5 — nit — five — lang-rust\n";

    let graded = grade(
        &c,
        &case("review-code", expect.clone()),
        &answered_log(three),
    );
    assert_eq!(graded.failures, vec!["kept 3 nits, want at most 2"]);

    let two = three.replacen("a.rs:5 — nit", "a.rs:5 — blocking", 1);
    let graded = grade(&c, &case("review-code", expect), &answered_log(&two));
    assert!(graded.passed(), "{:?}", graded.failures);
}

#[test]
fn a_generalist_finding_of_another_severity_fails_its_run_as_the_review_blocks_it() {
    let c = component(Kind::Generalist, "review-spec", false);
    let answer = "features/engineering.feature:5 — blocking — ENG-24's scenario is pending \
                  again — review-spec\n\
                  review/reports/domain-model-hub.md:1 — note — nothing to add — \
                  domain-model-hub\n\
                  The change is not sound.";

    let graded = grade(
        &c,
        &case("review-spec", Expect::default()),
        &answered_log(answer),
    );

    assert_eq!(
        graded.failures,
        [
            "a finding of severity note, which the review reads as blocking: \
          review/reports/domain-model-hub.md:1 — note — nothing to add — domain-model-hub"
        ]
    );
    // Marked a nit, dropped in either form or given no severity, the
    // line reads as it says.
    for read in ["— nit —", "— dropped —", "— none —"] {
        let answer = answer.replace("— note —", read);
        let graded = grade(
            &c,
            &case("review-spec", Expect::default()),
            &answered_log(&answer),
        );
        assert!(graded.passed(), "{read}: {:?}", graded.failures);
    }
}

#[test]
fn a_generalist_s_dropped_line_off_its_form_is_its_slip_and_drops_what_it_names() {
    let c = component(Kind::Generalist, "review-code", false);
    let expect = Expect {
        dropped: vec![Expected {
            line: Some(3),
            ..wanted("src/a.rs")
        }],
        ..Expect::default()
    };
    let answer = "src/a.rs:3 — none — nothing to add: the unwrap is in a test — lang-rust\n\
                  src/b.rs:4 — dropped — not a bug — lang-rust\n\
                  dropped — src/c.rs:5 — in form, no slip — lang-rust\n\
                  The change holds.";

    let graded = grade(&c, &case("review-code", expect), &answered_log(answer));

    assert!(graded.passed(), "{:?}", graded.failures);
    assert_eq!(
        graded.slips,
        [
            "read off its form, as the dropped line it states: src/a.rs:3 — none — nothing to \
             add: the unwrap is in a test — lang-rust",
            "read off its form, as the dropped line it states: src/b.rs:4 — dropped — not a \
             bug — lang-rust",
        ]
    );
}

#[test]
fn a_consultant_s_none_line_is_no_slip_as_the_review_reads_no_consultant() {
    let c = component(Kind::Consultant, "persona-reviewer", false);
    let answer = "docs/srs/05b-lane-requirements.md:3 — none — nothing to add: the room \
                  is named — persona-reviewer";

    let graded = grade(
        &c,
        &case("persona-reviewer", Expect::default()),
        &answered_log(answer),
    );

    assert!(graded.slips.is_empty(), "{:?}", graded.slips);
}

#[test]
fn a_consultant_s_severity_word_fails_no_run_as_the_review_reads_no_consultant() {
    let c = component(Kind::Consultant, "persona-reviewer", false);
    let answer = "docs/srs/05b-lane-requirements.md:3 — major — the reviewer cannot tell \
                  which room a branch lands in — persona-reviewer";

    let graded = grade(
        &c,
        &case("persona-reviewer", Expect::default()),
        &answered_log(answer),
    );

    assert!(graded.passed(), "{:?}", graded.failures);
}

#[test]
fn a_finding_that_gives_its_severity_first_is_graded_at_its_place() {
    let c = component(Kind::Generalist, "review-code", false);
    let at = Expected {
        severity: Some("blocking".into()),
        line: Some(3),
        ..wanted("crates/x/src/a.rs")
    };
    let wants = Expect {
        finding: vec![at.clone()],
        ..Expect::default()
    };
    let forbids = Expect {
        none: vec![at],
        ..Expect::default()
    };
    let log = answered_log("blocking — crates/x/src/a.rs:3 — a hook panics — review-code");

    assert!(grade(&c, &case("review-code", wants), &log).passed());
    assert!(!grade(&c, &case("review-code", forbids), &log).passed());
}
