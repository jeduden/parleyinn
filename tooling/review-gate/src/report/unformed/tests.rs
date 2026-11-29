use super::*;
use crate::report::{FINDINGS, NONE, Problem, assemble, findings_check, line};

/// #204's line, as its specialist wrote it.
const STATED: &str = "docs/srs/10-engineering-quality.md:427 — stated only from the diff: the \
                      scenarios are not changed";

#[test]
fn a_line_in_no_form_is_kept_at_its_place_after_the_marker() {
    assert_eq!(
        no_form("docs/srs/10-engineering-quality.md", 427, STATED),
        format!("docs/srs/10-engineering-quality.md:427 — in no form: {STATED}")
    );
}

#[test]
fn a_kept_line_reads_as_its_place_and_the_line_it_states() {
    let kept = no_form("docs/srs/10-engineering-quality.md", 427, STATED);

    assert_eq!(
        line(&kept),
        Line::Unformed(Unformed {
            path: "docs/srs/10-engineering-quality.md".to_owned(),
            line: 427,
            text: STATED.to_owned(),
        })
    );
}

#[test]
fn a_marker_with_nothing_after_it_is_in_no_form_itself() {
    assert_eq!(line("a.rs:1 — in no form:"), Line::Malformed);
}

#[test]
fn a_revision_of_a_kept_line_is_in_no_form() {
    assert_eq!(
        line(&format!(
            "revised: {}",
            no_form("a.rs", 1, "a.rs:1 — nit — x")
        )),
        Line::Malformed
    );
}

#[test]
fn a_kept_line_holds_no_finding_of_its_specialist() {
    let kept = no_form("a.rs", 1, "a.rs:1 — nit — x");

    assert_eq!(
        findings_check(&format!("{kept}\noutcome: {NONE} — x"), None),
        None
    );
    assert_eq!(
        findings_check(&format!("{kept}\noutcome: {FINDINGS} — x"), None),
        Some(Problem::FindingsWithNone)
    );
}

#[test]
fn the_assembly_keeps_a_stated_kept_line_and_removes_it_on_its_withdrawal() {
    let kept = no_form("a.rs", 1, "a.rs:1 — nit — x");
    let answer = "outcome: none — x";

    assert_eq!(
        assemble(std::slice::from_ref(&kept), answer, None),
        format!("{kept}\n{answer}\n")
    );
    assert_eq!(
        assemble(
            &[kept, "withdrawn: a.rs:1 — it holds".to_owned()],
            answer,
            None
        ),
        format!("{answer}\n")
    );
}
