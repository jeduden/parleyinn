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
fn the_checkout_s_review_run_reads_a_none_or_dropped_line_as_dropped_and_stores_no_note() {
    let work = TempDir::new().unwrap();

    let problems = review_run_reads_severities(&repo(), work.path());

    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn the_checkout_s_review_run_reads_a_finding_that_gives_its_severity_first() {
    let work = TempDir::new().unwrap();

    let problems = review_run_reads_severity_first(&repo(), work.path());

    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_finding_not_read_for_its_severity_standing_first_is_named() {
    let work = TempDir::new().unwrap();
    let problems = || stated_problems(work.path(), "blocking", "request_changes");
    assert_eq!(
        problems(),
        ["review-run wrote no review outcome that reads"]
    );
    write_outcome(
        work.path(),
        r#"{"verdict": "approve", "summary": "s", "findings": [
            {"path": "src/a.rs", "line": 1, "severity": "nit", "body": "a hook panics"}]}"#,
    );

    assert_eq!(
        problems(),
        [
            "a blocking finding that gives its severity first is not read: the review is \
             approve, not request_changes",
            "the blocking finding review-code answered with its severity first is not kept at \
             src/a.rs:1",
        ]
    );
}

#[test]
fn an_unread_line_left_out_is_named() {
    let work = TempDir::new().unwrap();
    assert_eq!(
        unread_problems(work.path()),
        ["review-run wrote no review outcome that reads"]
    );
    write_outcome(
        work.path(),
        r#"{"verdict": "approve", "summary": "s", "findings": []}"#,
    );

    assert_eq!(
        unread_problems(work.path()),
        [
            "a finding line it cannot read does not request changes: approve",
            "no blocking finding names the line `blocking — src/b.rs — a panic stops the hook`",
        ]
    );
}

#[test]
fn a_severity_first_review_that_cannot_run_is_named() {
    let (_dir, c) = checkout(&[]);
    let work = TempDir::new().unwrap();

    let problems = review_run_reads_severity_first(&c, work.path());

    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn a_dropping_line_not_read_as_dropped_is_named() {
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
        dropped_problems(work.path(), "dropped"),
        [
            "a line at src/a.rs:1 that gives dropped is not read as dropped: the review is \
             request_changes",
            "the summary does not count review-code's line at src/a.rs:1 that gives dropped: s",
            "review-code, whose line at src/a.rs:1 drops the finding, is named not reviewed",
        ]
    );

    write_outcome(
        work.path(),
        &format!(r#"{{"verdict": "approve", "summary": "Done.{COUNTED}", "findings": []}}"#),
    );
    fs::write(work.path().join(review_run::gaps::GAPS), "[]").unwrap();
    assert!(dropped_problems(work.path(), "none").is_empty());
}

#[test]
fn a_review_with_no_outcome_or_no_gaps_that_read_is_named() {
    let work = TempDir::new().unwrap();

    assert_eq!(
        dropped_problems(work.path(), "none"),
        ["review-run wrote no review outcome that reads"]
    );
    assert_eq!(
        noted_problems(work.path()),
        ["review-run wrote no review outcome that reads"]
    );

    write_outcome(
        work.path(),
        &format!(r#"{{"verdict": "approve", "summary": "Done.{COUNTED}", "findings": []}}"#),
    );
    let problems = dropped_problems(work.path(), "none");
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("read "), "{problems:?}");
}

#[test]
fn a_note_that_does_not_block_with_its_word_is_named() {
    let work = TempDir::new().unwrap();
    write_outcome(
        work.path(),
        r#"{"verdict": "approve", "summary": "s", "findings": [
            {"path": "src/a.rs", "line": 1, "severity": "nit", "body": "a hook panics"}]}"#,
    );

    assert_eq!(
        noted_problems(work.path()),
        [
            "a finding of severity note does not request changes: approve",
            "the finding of severity note review-code answered at src/a.rs:1 is not kept as \
             blocking with its word",
        ]
    );
}

#[test]
fn a_review_that_cannot_run_is_named() {
    let (_dir, c) = checkout(&[]);
    let work = TempDir::new().unwrap();

    let problems = review_run_reads_severities(&c, work.path());

    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("read .claude/agents/lang-rust.md: "),
        "{problems:?}"
    );
}
