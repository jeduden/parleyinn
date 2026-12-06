use super::*;

use testkit::TempDir;

fn repo() -> Checkout {
    Checkout::new(&testkit::repo_root())
}

fn job() -> String {
    let flow = load(&repo(), WORKFLOW).unwrap();
    flow.jobs.into_iter().find(|j| j.name == JOB).unwrap().text
}

/// The review job with `from` replaced by `to`, which must be there.
fn mutated(from: &str, to: &str) -> String {
    let text = job();
    assert!(text.contains(from), "{from}");
    text.replacen(from, to, 1)
}

fn mentions(problems: &[String], text: &str) -> bool {
    problems.iter().any(|p| p.contains(text))
}

#[test]
fn the_checkout_s_review_writes_and_keeps_its_token_usage_report() {
    let work = TempDir::new().unwrap();

    assert_eq!(usage_problems(&repo(), work.path()), Ok(Vec::new()));
}

#[test]
fn a_workflow_without_the_review_job_is_named() {
    let dir = TempDir::new().unwrap();
    let flow = dir.path().join(WORKFLOW);
    std::fs::create_dir_all(flow.parent().unwrap()).unwrap();
    std::fs::write(&flow, "jobs:\n  other:\n    steps:\n      - run: x\n").unwrap();
    let work = TempDir::new().unwrap();

    let got = usage_problems(&Checkout::new(dir.path()), work.path());

    assert_eq!(got, Err(format!("{WORKFLOW} has no job {JOB}")));
}

#[test]
fn a_workflow_that_cannot_be_read_is_an_error() {
    let dir = TempDir::new().unwrap();
    let work = TempDir::new().unwrap();

    assert!(usage_problems(&Checkout::new(dir.path()), work.path()).is_err());
}

#[test]
fn a_job_with_no_usage_step_is_named() {
    let text = mutated(USAGE_RUN, "-p review-run -- nothing");

    let got = workflow_problems(&text);

    assert!(
        mentions(&got, "no step writes the token-usage report"),
        "{got:?}"
    );
}

#[test]
fn a_usage_step_before_the_review_or_after_the_scrub_is_named() {
    let before = mutated(REVIEW_RUN, "-p review-run -- --other");
    let got = workflow_problems(&before);
    assert!(mentions(&got, "not written after the review"), "{got:?}");

    let after = mutated("review-eval -- scrub", "review-eval -- nothing");
    let got = workflow_problems(&after);
    assert!(mentions(&got, "written after the scrub"), "{got:?}");
}

#[test]
fn a_usage_step_that_runs_only_with_the_review_or_can_fail_it_is_named() {
    let step = "      - name: x\n        run: |\n          cargo run -p review-run -- usage\n";
    let got = usage_step_problems(step);
    assert_eq!(got.len(), 7, "{got:?}");

    let strict = format!("{step}          set -e\n");
    assert!(mentions(
        &usage_step_problems(&strict),
        "fails the review on a failed command"
    ));
    let piped = format!("{step}          set -o pipefail\n");
    assert!(mentions(
        &usage_step_problems(&piped),
        "fails the review on a failed command"
    ));
}

#[test]
fn a_scrub_that_leaves_the_report_out_is_named() {
    let text = mutated(
        "--path review/dispatch.json --path review/usage",
        "--path review/dispatch.json --path review/usage.json",
    );

    let got = workflow_problems(&text);

    assert!(
        mentions(&got, "not scrubbed of the Claude token"),
        "{got:?}"
    );
}

#[test]
fn an_upload_that_is_missing_or_before_the_scrub_is_named() {
    let missing = mutated(UPLOAD_NAME, "name: other");
    assert!(mentions(
        &workflow_problems(&missing),
        "no step uploads the token-usage report"
    ));

    let none = mutated("review-eval -- scrub", "review-eval -- nothing");
    assert!(mentions(
        &workflow_problems(&none),
        "uploaded before the scrub"
    ));
}

#[test]
fn an_upload_missing_what_it_needs_is_named_for_each() {
    let got = upload_problems("uses: actions/upload-artifact@x\n");

    assert_eq!(got.len(), 6, "{got:?}");
    assert!(mentions(&got, "wait for the scrub to succeed"));
    assert!(mentions(&got, "90 days"));
    assert!(mentions(&got, "may fail the review"));
}

#[test]
fn a_fetch_that_is_not_main_s_or_may_fail_the_review_is_named() {
    assert_eq!(
        previous_problems(&repo().read(PREVIOUS_SCRIPT).unwrap()),
        Vec::<String>::new()
    );

    let got = previous_problems("echo\n");

    assert_eq!(got.len(), 4, "{got:?}");
    assert!(mentions(&got, "main's review workflow's artifacts"));
}
