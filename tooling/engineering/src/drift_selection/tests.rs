use std::fs;

use testkit::TempDir;

use super::*;

/// The problems of a checkout whose CI workflow is the repository's
/// with its first `old` swapped for `new`.
fn drifted(old: &str, new: &str) -> Vec<String> {
    let real = Checkout::new(&testkit::repo_root()).read_raw(CI).unwrap();
    assert!(real.contains(old), "{old:?}");
    let tmp = TempDir::new().unwrap();
    fs::create_dir_all(tmp.path().join(".github/workflows")).unwrap();
    fs::write(tmp.path().join(CI), real.replacen(old, new, 1)).unwrap();
    check(&Checkout::new(tmp.path())).unwrap()
}

fn names(problems: &[String], want: &str) {
    assert!(
        problems.iter().any(|p| p.contains(want)),
        "{want}: {problems:?}"
    );
}

#[test]
fn the_checkout_s_workflow_leaves_no_drift_uninjected() {
    let checkout = Checkout::new(&testkit::repo_root());

    assert_eq!(check(&checkout).unwrap(), Vec::<String>::new());
}

#[test]
fn a_base_named_on_a_push_is_found() {
    let found = drifted(SINCE, "DRIFT_SINCE: HEAD^1");

    names(&found, "sets DRIFT_SINCE on more than a pull request");
    names(&found, "job drift-plan lacks");
}

#[test]
fn a_missing_line_or_job_is_found() {
    names(
        &drifted("needs: drift-plan\n", "needs: lint\n"),
        "job drift lacks \"needs: drift-plan\"",
    );
    names(
        &drifted("  drift-plan:\n", "  plan:\n"),
        "no job drift-plan",
    );
    names(&drifted("\n  drift:\n", "\n  drifts:\n"), "no job drift in");
}

#[test]
fn a_run_narrowed_or_not_required_is_found() {
    names(
        &drifted(
            "DRIFT_WORK_DIR:",
            "DRIFT_TOUCHING: a.md\n      DRIFT_WORK_DIR:",
        ),
        "DRIFT_TOUCHING",
    );
    names(
        &drifted("drift-plan, drift,", "drift,"),
        "the ci job does not need drift-plan",
    );
    names(
        &drifted("  drift:\n    name:", "  drift:\n    if: false\n    name:"),
        "job drift may be skipped",
    );
    names(
        &drifted("  push:\n    branches: [main]\n", ""),
        "does not run on a push to main",
    );
}

#[test]
fn a_full_run_that_saves_no_build_is_found() {
    names(
        &drifted("      full: ${{ steps.plan.outputs.full }}\n", ""),
        "job drift-plan lacks \"full: ${{ steps.plan.outputs.full }}\"",
    );
    names(
        &drifted("DRIFT_SAVE: ", "DRIFT_SAVED: "),
        "job drift lacks \"DRIFT_SAVE: ",
    );
}

#[test]
fn an_unreadable_workflow_is_an_error() {
    let tmp = TempDir::new().unwrap();

    assert!(check(&Checkout::new(tmp.path())).unwrap_err().contains(CI));
}
