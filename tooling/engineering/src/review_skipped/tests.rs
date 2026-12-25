use std::fs;

use testkit::TempDir;

use super::*;

/// Writes `outcome` as the review outcome under `dir`.
fn outcome(dir: &Path, outcome: &str) {
    let path = dir.join(review_run::OUTCOME);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, outcome).unwrap();
}

#[test]
fn the_checkout_s_review_run_asks_a_generalist_once_more_for_the_places_it_skipped() {
    let work = TempDir::new().unwrap();
    let checkout = Checkout::new(&testkit::repo_root());

    let problems = review_run_asks_for_skipped_places(&checkout, work.path());

    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_review_that_cannot_run_is_named() {
    let work = TempDir::new().unwrap();
    let checkout = Checkout::new(&work.path().join("none"));

    let problems = review_run_asks_for_skipped_places(&checkout, work.path());

    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn a_place_not_weighed_and_a_question_not_counted_are_named() {
    let work = TempDir::new().unwrap();
    assert_eq!(
        weighed_problems(work.path()),
        ["review-run wrote no review outcome that reads"]
    );
    outcome(
        work.path(),
        r#"{"verdict": "request_changes", "summary": "s", "findings": []}"#,
    );

    let problems = weighed_problems(work.path());

    assert_eq!(
        problems[..3],
        [
            "a skipped place weighed when asked once more is not read: the review is \
             request_changes",
            "review-code's nit at src/a.rs:1 is not kept",
            "review-code's nit at src/z.rs:9 is not kept",
        ]
    );
    assert!(
        problems[3].starts_with("the review's spend does not read: "),
        "{problems:?}"
    );
}

#[test]
fn a_blocking_finding_withdrawn_by_the_question_is_named() {
    let work = TempDir::new().unwrap();
    let want = "the blocking finding review-code answered at src/z.rs:9 is withdrawn by the \
                question on src/a.rs:1";
    assert_eq!(withdrawn_problems(work.path()), [want]);
    outcome(
        work.path(),
        r#"{"verdict": "request_changes", "summary": "s", "findings": [
            {"path": "src/z.rs", "line": 9, "severity": "blocking", "body": "b"}]}"#,
    );

    assert!(withdrawn_problems(work.path()).is_empty());
}

#[test]
fn a_question_that_names_no_skipped_place_is_named() {
    let prompts = |question: &str| ["weigh".to_owned(), question.to_owned()];

    assert!(prompt_problems(&prompts("weigh\n- `src/a.rs:1`\n")).is_empty());
    assert!(prompt_problems(&[]).is_empty());
    assert_eq!(
        prompt_problems(&prompts("weigh")),
        ["review-code is not told that it skipped src/a.rs:1"]
    );
}
