use std::fs;

use super::*;
use crate::tests::checkout;

use testkit::TempDir;

fn repo() -> Checkout {
    Checkout::new(&testkit::repo_root())
}

fn write_outcome(dir: &Path, text: &str) {
    fs::create_dir_all(dir.join("review")).unwrap();
    fs::write(dir.join(review_run::OUTCOME), text).unwrap();
}

#[test]
fn the_checkout_s_review_run_hands_its_generalist_a_line_it_keeps_in_no_form() {
    let work = TempDir::new().unwrap();

    let problems = review_run_hands_kept_lines(&repo(), work.path());

    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_dropped_line_that_blocks_goes_uncounted_or_leaves_its_generalist_unreviewed_is_named() {
    let work = TempDir::new().unwrap();
    write_outcome(
        work.path(),
        r#"{"verdict": "request_changes", "summary": "s", "findings": []}"#,
    );
    fs::write(
        work.path().join(review_run::gaps::GAPS),
        r#"[{"name": "review-code", "kind": "generalist",
            "reason": "partial: weighed no finding at src/a.rs:1"}]"#,
    )
    .unwrap();

    assert_eq!(
        dropped_problems(work.path()),
        [
            "a line kept in no form at src/a.rs:1 that review-code dropped blocks the review: \
             request_changes",
            "the summary does not count the line kept in no form at src/a.rs:1: s",
            "review-code, which dropped the line kept at src/a.rs:1, is named not reviewed",
        ]
    );

    write_outcome(
        work.path(),
        &format!(r#"{{"verdict": "approve", "summary": "Done. {COUNTED}.", "findings": []}}"#),
    );
    fs::write(work.path().join(review_run::gaps::GAPS), "[]").unwrap();
    assert!(dropped_problems(work.path()).is_empty());
}

#[test]
fn a_kept_line_that_does_not_block_is_named() {
    let work = TempDir::new().unwrap();
    write_outcome(
        work.path(),
        r#"{"verdict": "approve", "summary": "s", "findings": [
            {"path": "src/a.rs", "line": 1, "severity": "nit", "body": "a hook panics"}]}"#,
    );

    assert_eq!(
        kept_problems(work.path()),
        [
            "a line kept in no form at src/a.rs:1 that review-code kept as blocking does not \
             request changes: approve",
            "the line kept in no form at src/a.rs:1 is not the blocking finding review-code kept",
        ]
    );
}

#[test]
fn a_review_with_no_outcome_or_no_gaps_that_read_is_named() {
    let work = TempDir::new().unwrap();

    assert_eq!(
        dropped_problems(work.path()),
        ["review-run wrote no review outcome that reads"]
    );
    assert_eq!(
        kept_problems(work.path()),
        ["review-run wrote no review outcome that reads"]
    );

    write_outcome(
        work.path(),
        &format!(r#"{{"verdict": "approve", "summary": "{COUNTED}", "findings": []}}"#),
    );
    let problems = dropped_problems(work.path());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("read "), "{problems:?}");
}

#[test]
fn a_review_that_cannot_run_is_named_for_each_weighing() {
    let (_dir, c) = checkout(&[]);
    let work = TempDir::new().unwrap();

    let problems = review_run_hands_kept_lines(&c, work.path());

    assert_eq!(problems.len(), WEIGHINGS.len(), "{problems:?}");
    for ((name, _, _), problem) in WEIGHINGS.iter().zip(&problems) {
        let unread = format!("{name}: read .claude/agents/lang-rust.md: ");
        assert!(problem.starts_with(&unread), "{problem}");
    }
}
