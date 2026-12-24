use super::*;

#[test]
fn the_checkout_s_review_keeps_an_evaluation_only_under_an_equal_plan() {
    let checkout = Checkout::new(&testkit::repo_root());
    let work = testkit::TempDir::new().unwrap();

    assert_eq!(
        kept_evaluation_problems(&checkout, work.path()),
        Ok(Vec::<String>::new())
    );
}

/// The check's problems with a copy of the checkout's two scripts, `old`
/// in `script` replaced by `new`.
fn drifted(script: &str, old: &str, new: &str) -> Result<Vec<String>, String> {
    let copy = testkit::TempDir::new().unwrap();
    fs::create_dir(copy.path().join("scripts")).unwrap();
    for name in [RUN, READ] {
        let mut text = fs::read_to_string(testkit::repo_root().join(name)).unwrap();
        if name == script {
            assert!(text.contains(old), "{name} holds no {old:?}");
            text = text.replace(old, new);
        }
        fs::write(copy.path().join(name), text).unwrap();
    }
    let work = testkit::TempDir::new().unwrap();

    kept_evaluation_problems(&Checkout::new(copy.path()), work.path())
}

#[test]
fn a_review_that_keeps_an_evaluation_under_any_plan_is_named() {
    assert_eq!(
        drifted(READ, "'. == $plan'", "true").unwrap(),
        [
            "a review that finds an evaluation from before a consent that changed the plan \
             keeps it, want runs its own plan's cases",
            "a review that finds an evaluation under a consent that no longer stands keeps it, \
             want runs its own plan's cases",
        ]
    );
}

#[test]
fn a_plan_left_before_its_cases_are_decided_is_named() {
    assert_eq!(
        drifted(
            RUN,
            "> eval-plan.json",
            "| tee review-eval/plan.json > eval-plan.json"
        )
        .unwrap(),
        [
            "a review that finds an evaluation whose harness panicked keeps it, want runs its \
             own plan's cases",
            "a review that finds an evaluation whose output held the Claude Code OAuth token \
             keeps it, want runs its own plan's cases",
        ]
    );
}

#[test]
fn an_evaluation_that_left_no_plan_is_named() {
    assert_eq!(
        drifted(RUN, "cp eval-plan.json review-eval/plan.json\n", "").unwrap(),
        [
            "a review that finds an evaluation under an equal plan runs its own plan's cases, \
             want keeps it",
            "a review that finds an evaluation with a failed case under an equal plan runs its \
             own plan's cases, want keeps it",
        ]
    );
}

#[test]
fn an_evaluation_that_left_no_findings_and_succeeds_is_named() {
    assert_eq!(
        drifted(RUN, " || [ ! -e review-eval/findings.json ]", "").unwrap(),
        [
            "scripts/review-eval-run-cases.sh succeeds for an evaluation that stopped before its \
          first case"
        ]
    );
}

#[test]
fn an_earlier_evaluation_s_files_left_for_the_next_are_named() {
    let problems = drifted(READ, "  rm -rf review-eval\n", "").unwrap();

    assert_eq!(problems.len(), 5, "{problems:?}");
    assert_eq!(
        problems[0],
        "a review that finds an evaluation from before a consent that changed the plan runs its \
         own plan's cases over its files, want runs its own plan's cases"
    );
}

#[test]
fn a_script_that_fails_where_it_must_not_fails_the_check_with_what_it_said() {
    let err = drifted(RUN, "set -e\n\n", "echo why; echo and >&2; exit 1\n").unwrap_err();

    assert_eq!(
        err,
        format!("an evaluation under an equal plan: {RUN} failed: why\nand")
    );
}

#[test]
fn a_work_directory_that_is_not_there_fails_the_check() {
    let work = testkit::TempDir::new().unwrap();
    let checkout = Checkout::new(&testkit::repo_root());

    let err = kept_evaluation_problems(&checkout, &work.path().join("none")).unwrap_err();

    assert!(err.starts_with("make "), "{err}");
}

#[test]
fn a_decision_is_read_from_the_step_s_outputs_and_the_files_left() {
    assert_eq!(decision("empty=kept\n", true), KEEPS);
    assert_eq!(decision("empty=false\n", false), RUNS);
    assert_eq!(
        decision("empty=false\n", true),
        "runs its own plan's cases over its files"
    );
    assert_eq!(decision("empty=kept\n", false), r#"writes "empty=kept\n""#);
    assert_eq!(decision("", false), r#"writes """#);
}
