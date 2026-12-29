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
    assert_eq!(got.len(), 10, "{got:?}");
    assert!(
        mentions(&got, "gives review-run usage no --credential"),
        "{got:?}"
    );
    assert!(
        mentions(&got, "no deadline on review-run usage (ENG-03)"),
        "{got:?}"
    );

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

    assert_eq!(got.len(), 7, "{got:?}");
    assert!(mentions(&got, "wait for the scrub to succeed"));
    assert!(mentions(&got, "90 days"));
    assert!(mentions(&got, "may fail the review"));
    assert!(mentions(&got, "earlier attempt's report on a rerun"));
}

#[test]
fn a_fetch_that_is_not_main_s_or_may_fail_the_review_is_named() {
    assert_eq!(
        previous_problems(&repo().read(PREVIOUS_SCRIPT).unwrap()),
        Vec::<String>::new()
    );

    let got = previous_problems("echo\n");

    assert_eq!(got.len(), 7, "{got:?}");
    assert!(mentions(&got, "main's review workflow's artifacts"));
}

#[test]
fn a_call_to_the_forge_without_a_deadline_is_named() {
    let script = repo().read(PREVIOUS_SCRIPT).unwrap();
    let bare = script.replacen("timeout 120 gh api --paginate", "gh api --paginate", 1);

    let got = previous_problems(&bare);

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(mentions(&got, "no deadline (ENG-03): gh api --paginate"));
    assert!(!undeadlined("  # gh api is called below"));
    assert!(!undeadlined("  timeout 60 gh api x"));
    assert!(undeadlined("  gh api x"));
}

#[test]
fn a_previous_report_looked_for_among_every_artifact_of_the_repository_is_named() {
    let script = repo().read(PREVIOUS_SCRIPT).unwrap();
    let unnamed = script.replacen("artifacts?name=review-usage-$PULL&", "artifacts?", 1);

    let got = previous_problems(&unnamed);

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(
        mentions(&got, "a review lists every artifact of the repository"),
        "{got:?}"
    );
}

/// A job of the review, the usage report's step and the scrub in the
/// order `order` names them: `r` the review, `u` the report, `s` the scrub.
fn ordered(order: &str) -> String {
    order
        .chars()
        .map(|c| match c {
            'r' => "      - name: r\n        run: cargo run -p review-run -- --workdir .\n",
            'u' => "      - name: u\n        run: cargo run -p review-run -- usage\n",
            _ => "      - name: s\n        run: cargo run -p review-eval -- scrub --path review/usage\n",
        })
        .collect()
}

#[test]
fn a_usage_step_misordered_among_steps_that_all_exist_is_named() {
    let right = run_problems(&ordered("rus"));
    assert!(!mentions(&right, "after the review"), "{right:?}");
    assert!(!mentions(&right, "after the scrub"), "{right:?}");

    let early = run_problems(&ordered("urs"));
    assert!(
        mentions(&early, "not written after the review"),
        "{early:?}"
    );
    assert!(!mentions(&early, "after the scrub"), "{early:?}");

    let late = run_problems(&ordered("rsu"));
    assert!(mentions(&late, "written after the scrub"), "{late:?}");
    assert!(!mentions(&late, "not written after the review"), "{late:?}");
}

#[test]
fn a_usage_step_that_runs_for_a_reused_review_or_is_missing_is_named() {
    assert_eq!(reuse_problems(&job()), Vec::<String>::new());

    let unguarded = mutated(
        " && steps.verdict.outputs.reused != 'true'\n        env:\n          GH_TOKEN",
        "\n        env:\n          GH_TOKEN",
    );
    let got = reuse_problems(&unguarded);
    assert!(mentions(&got, "runs for a reused review"), "{got:?}");

    assert!(mentions(&reuse_problems(""), "no step writes"));
}
