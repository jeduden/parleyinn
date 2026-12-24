use testkit::TempDir;

use super::*;

fn repo() -> Checkout {
    Checkout::new(&testkit::repo_root())
}

#[test]
fn the_checkout_s_review_settles_what_the_stakeholder_ruled_on() {
    let work = TempDir::new().unwrap();

    assert_eq!(review_settles(&repo(), work.path()), Ok(Vec::new()));
}

#[test]
fn a_checkout_without_the_workflow_or_its_review_job_is_named() {
    let dir = TempDir::new().unwrap();
    let c = Checkout::new(dir.path());
    assert!(
        review_settles(&c, dir.path())
            .unwrap_err()
            .contains("review.yml")
    );

    let flows = dir.path().join(".github/workflows");
    fs::create_dir_all(&flows).unwrap();
    fs::write(
        flows.join("review.yml"),
        "on:\n  push:\njobs:\n  other:\n    steps: []\n",
    )
    .unwrap();
    assert_eq!(
        review_settles(&c, dir.path()),
        Ok(vec![format!("{WORKFLOW} has no job {JOB}")])
    );
}

#[test]
fn a_job_that_hands_the_rulings_to_no_step_is_named() {
    assert_eq!(wiring_problems("      - run: true\n").len(), 4);
    let flow = load(&repo(), WORKFLOW).unwrap();
    let job = flow.jobs.into_iter().find(|j| j.name == JOB).unwrap().text;
    assert_eq!(wiring_problems(&job), Vec::<String>::new());
    // Each use of the flag is its own step's.
    assert_eq!(wiring_problems(&job.replace(RULINGS, "")).len(), 2);
}

#[test]
fn an_outcome_that_hides_a_handle_or_settles_nothing_is_named() {
    let of = |verdict: &str, severity: &str, body: &str| ReviewOutcome {
        verdict: verdict.to_owned(),
        findings: vec![review_gate::Finding {
            severity: severity.to_owned(),
            body: body.to_owned(),
            ..review_gate::Finding::default()
        }],
        ..ReviewOutcome::default()
    };
    let open = of(APPROVE_VERDICT, BLOCKING, "x");
    assert_eq!(open_problems(&open, &["h".to_owned()]).len(), 2);
    assert_eq!(open_problems(&open, &[]).len(), 2);

    let stalled = of(REQUEST_CHANGES_VERDICT, BLOCKING, &format!("[h] {RULING}"));
    assert_eq!(settled_problems("a review", &stalled).len(), 3);
    let settled = of(APPROVE_VERDICT, "nit", "[h] settled, accepted: x");
    assert_eq!(settled_problems("a review", &settled), Vec::<String>::new());
}

#[test]
fn a_kept_review_that_cannot_be_settled_is_an_error_saying_why() {
    let dir = TempDir::new().unwrap();
    let rulings = rule_on(dir.path(), &["h".to_owned()]).unwrap();

    let err = settle_kept(dir.path(), &rulings).unwrap_err();

    assert!(err.starts_with("review-run previous: read "), "{err}");
    assert!(err.contains("raised.json"), "{err}");
}

#[test]
fn an_agent_that_did_not_run_must_still_block_by_its_name_whatever_was_ruled() {
    let of = |verdict: &str, severity: &str, body: &str| {
        own_outcome_problems(&ReviewOutcome {
            verdict: verdict.to_owned(),
            findings: vec![review_gate::Finding {
                severity: severity.to_owned(),
                body: body.to_owned(),
                ..review_gate::Finding::default()
            }],
            ..ReviewOutcome::default()
        })
    };
    let did_not_run = format!("{GAP} did not run");

    assert!(of(REQUEST_CHANGES_VERDICT, BLOCKING, &did_not_run).is_empty());
    for (verdict, severity, body) in [
        (APPROVE_VERDICT, BLOCKING, did_not_run.as_str()),
        (REQUEST_CHANGES_VERDICT, "nit", &did_not_run),
        (REQUEST_CHANGES_VERDICT, BLOCKING, "another finding"),
    ] {
        let got = of(verdict, severity, body);
        assert_eq!(got.len(), 1, "{verdict} {severity} {body}");
        assert!(
            got[0].contains("settled the finding on an agent that did not run"),
            "{got:?}"
        );
    }
}
