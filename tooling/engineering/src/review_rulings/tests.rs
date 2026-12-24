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
    assert_eq!(
        wiring_problems("      - run: true\n"),
        [
            "the review is not given the stakeholder's rulings",
            "the review outcome as raised is not scrubbed of the Claude token",
        ]
    );
    let flow = load(&repo(), WORKFLOW).unwrap();
    let job = flow.jobs.into_iter().find(|j| j.name == JOB).unwrap().text;
    assert_eq!(wiring_problems(&job), Vec::<String>::new());
    assert_eq!(
        wiring_problems(&job.replace(RULINGS, "")),
        ["the review is not given the stakeholder's rulings"]
    );
}

#[test]
fn a_job_that_collects_the_comments_after_its_review_or_never_is_named() {
    let workflow = repo().read(WORKFLOW).unwrap();
    assert_eq!(collecting_problems(&workflow), Vec::<String>::new());
    let never = workflow.replace(COLLECTS, "\n        run: true\n");
    let after = format!("{never}{COLLECTS}");

    for drifted in [never, after] {
        assert_eq!(
            collecting_problems(&drifted),
            ["the review job does not collect the stakeholder's comments before its review"]
        );
    }
}

#[test]
fn an_outcome_that_is_missing_or_does_not_read_is_named_with_why() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join(review_run::OUTCOME);
    let at = file.display();

    assert_eq!(
        outcome(dir.path()).unwrap_err(),
        format!("read {at}: No such file or directory (os error 2)")
    );
    fs::create_dir(dir.path().join(review_run::REVIEW)).unwrap();
    fs::write(&file, "{").unwrap();
    let err = outcome(dir.path()).unwrap_err();
    let malformed = format!("{at}: review: malformed review outcome: ");
    assert!(err.starts_with(&malformed), "{err}");
}

#[test]
fn rulings_that_cannot_be_written_are_named_with_why() {
    let dir = TempDir::new().unwrap();
    let nowhere = dir.path().join("none");

    assert_eq!(
        rule_on(&nowhere, &[]).unwrap_err(),
        format!(
            "write {}/rulings.json: No such file or directory (os error 2)",
            nowhere.display()
        )
    );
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
    for handles in [&["h".to_owned()][..], &[]] {
        assert_eq!(
            open_problems(&open, handles),
            [
                "a stalled finding no ruling settled does not request changes",
                "a finding does not show the handle a ruling names it by",
            ]
        );
    }

    let stalled = of(REQUEST_CHANGES_VERDICT, BLOCKING, &format!("[h] {RULING}"));
    assert_eq!(
        settled_problems("a review", &stalled),
        [
            "a review whose every blocking finding a ruling settled does not approve",
            "a review still names a settled finding stalled",
            "a review does not list a settled finding as a nit",
        ]
    );
    let settled = of(APPROVE_VERDICT, "nit", "[h] settled, accepted: x");
    assert_eq!(settled_problems("a review", &settled), Vec::<String>::new());
}

#[test]
fn a_review_that_leaves_a_ruling_uncounted_or_unexplained_is_named() {
    let said = format!("verdict=approve\nsettled=2\n{IGNORED}\n");

    assert_eq!(counted_problems("a review", &said, 2), Vec::<String>::new());
    for said in [
        said.replace("settled=2", "settled=1"),
        said.replace("rulings_ignored=4", "rulings_ignored=3"),
        said.replace("1 not in the form of one; ", ""),
        "verdict=approve\n".to_owned(),
    ] {
        let got = counted_problems("a review", &said, 2);
        assert_eq!(got.len(), 1, "{said}");
        assert!(
            got[0].starts_with("a review does not say in the job summary how many"),
            "{got:?}"
        );
    }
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
