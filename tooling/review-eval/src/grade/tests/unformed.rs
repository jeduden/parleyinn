//! A specialist's line that does not read yet names a place: the review
//! keeps it there in no form for its generalist to weigh as it states,
//! so it slips and fails no run on its own. It is no finding of the
//! specialist's, so it stands for none a case wants, but it is a claim
//! at its place the generalist must weigh, so it fails a case that
//! forbids a finding there (ENG-32).

use super::*;

/// A line at `crates/x/src/a.rs:12` that cites no id.
const BARE: &str = "crates/x/src/a.rs:12 — if not addressed: an unwrap outside tests panics";

/// The slip of `line`, kept in no form.
fn kept(line: &str) -> String {
    format!("kept at its place in no form, for its generalist to weigh as it states: {line}")
}

#[test]
fn a_line_kept_in_no_form_slips_and_the_rest_is_graded() {
    let c = component(Kind::Specialist, "lang-rust", true);
    let bare = "crates/x/src/b.rs:3 — if not addressed: a panic";
    let log = stated_log(&[bare, UNWRAP], "outcome: findings — it unwraps.");
    let expect = Expect {
        outcome: vec!["findings".into()],
        finding: vec![Expected {
            severity: Some("blocking".into()),
            ..wanted("crates/x/src/a.rs")
        }],
        ..Expect::default()
    };

    let graded = grade(&c, &case("lang-rust", expect), &log);

    assert_eq!(graded.failures, Vec::<String>::new());
    assert_eq!(graded.slips, [kept(bare)]);
}

#[test]
fn a_finding_stated_only_in_no_form_is_no_finding_a_case_wants() {
    let c = component(Kind::Specialist, "lang-rust", true);
    let log = stated_log(&[BARE], "outcome: findings — it unwraps.");
    let expect = Expect {
        finding: vec![wanted("crates/x/src/a.rs")],
        ..Expect::default()
    };

    let graded = grade(&c, &case("lang-rust", expect), &log);

    assert_eq!(graded.failures, ["no finding at crates/x/src/a.rs"]);
    assert_eq!(
        graded.slips,
        [
            "answered outcome findings, which its lines contradict, so the review gives none"
                .to_owned(),
            kept(BARE),
        ]
    );
}

#[test]
fn a_line_kept_in_no_form_where_a_case_forbids_a_finding_fails_its_run() {
    let c = component(Kind::Specialist, "lang-rust", true);
    let log = stated_log(&[BARE], "outcome: none — x.");
    let expect = Expect {
        outcome: vec!["none".into()],
        none: vec![wanted("crates/x/src/a.rs")],
        ..Expect::default()
    };

    let graded = grade(&c, &case("lang-rust", expect), &log);

    assert_eq!(
        graded.failures,
        [format!(
            "a finding at crates/x/src/a.rs: crates/x/src/a.rs:12 — in no form: {BARE}"
        )]
    );
    assert_eq!(graded.slips, [kept(BARE)]);
}

#[test]
fn a_line_kept_in_no_form_holds_what_its_report_holds() {
    let c = component(Kind::Specialist, "lang-rust", true);
    let log = stated_log(&[BARE], "outcome: none — x.");
    let expect = Expect {
        absent: vec!["outside tests".into()],
        ..Expect::default()
    };

    let graded = grade(&c, &case("lang-rust", expect), &log);

    assert_eq!(graded.failures, ["holds \"outside tests\""]);
}

#[test]
fn a_line_naming_no_place_fails_its_run_and_the_rest_is_graded() {
    let c = component(Kind::Specialist, "lang-rust", true);
    let bad = "path:line — if not addressed: an unwrap — ENG-16";
    let log = stated_log(&[bad, UNWRAP], "outcome: findings — x.");
    let expect = Expect {
        finding: vec![wanted("crates/x/src/a.rs")],
        ..Expect::default()
    };

    let graded = grade(&c, &case("lang-rust", expect), &log);

    assert_eq!(graded.failures.len(), 1, "{:?}", graded.failures);
    assert!(
        graded.failures[0].starts_with("report line does not read: ")
            && graded.failures[0].ends_with(&format!("`{bad}`")),
        "{:?}",
        graded.failures
    );
    assert!(graded.slips.is_empty(), "{:?}", graded.slips);
}
