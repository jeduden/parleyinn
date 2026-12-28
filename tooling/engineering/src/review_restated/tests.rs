use std::fs;

use testkit::TempDir;

use super::*;

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn the_checkout_s_review_run_asks_a_generalist_once_more_for_a_line_it_cannot_read() {
    let work = TempDir::new().unwrap();
    let checkout = Checkout::new(&testkit::repo_root());

    let problems = review_run_asks_once_more(&checkout, work.path());

    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_review_that_cannot_run_is_named() {
    let work = TempDir::new().unwrap();
    let checkout = Checkout::new(&work.path().join("none"));

    let problems = review_run_asks_once_more(&checkout, work.path());

    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn a_line_not_taken_and_a_question_not_counted_are_named() {
    let work = TempDir::new().unwrap();
    assert_eq!(
        taken_problems(work.path()),
        ["review-run wrote no review outcome that reads"]
    );
    write(
        work.path(),
        review_run::OUTCOME,
        r#"{"verdict": "request_changes", "summary": "s", "findings": []}"#,
    );
    let first = [
        "a nit written again in form is not read: the review is request_changes",
        "the nit review-code wrote again in form is not kept at src/a.rs:1",
    ];

    let unread = taken_problems(work.path());
    assert_eq!(unread[..2], first);
    assert!(
        unread[2].starts_with("the review's spend does not read: "),
        "{unread:?}"
    );

    write(
        work.path(),
        review_run::spend::SPEND,
        r#"{"spent_usd": 0.02}"#,
    );
    assert_eq!(
        taken_problems(work.path())[2],
        "the review's spend is 0.02 USD, not 0.03: the question is not counted in it"
    );
}

#[test]
fn a_line_left_out_is_named() {
    let work = TempDir::new().unwrap();
    assert_eq!(
        standing_problems(work.path(), SLIP),
        ["review-run wrote no review outcome that reads"]
    );
    write(
        work.path(),
        review_run::OUTCOME,
        r#"{"verdict": "approve", "summary": "s", "findings": []}"#,
    );

    assert_eq!(
        standing_problems(work.path(), SLIP),
        [
            format!("`{SLIP}`, not written again in form, does not request changes: approve"),
            format!("no blocking finding names the line `{SLIP}`"),
        ]
    );
}

#[test]
fn a_generalist_not_asked_or_asked_twice_is_named() {
    assert!(asked_problems(2).is_empty());
    for runs in [1, 3] {
        assert_eq!(
            asked_problems(runs),
            [format!(
                "review-run ran review-code {runs} times, not twice: its weighing, and the one \
                 question"
            )]
        );
    }
}
