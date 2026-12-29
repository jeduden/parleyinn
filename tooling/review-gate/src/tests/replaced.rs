//! Two CI runs on one commit: what the older run, replaced by the
//! newer one, leaves on the head, and what of it still counts.

use super::*;

const ACTIONS: i64 = 15_368;
/// The check suite of the older CI run, and of the newer one.
const OLD: i64 = 1;
const NEW: i64 = 2;
/// A check suite of another workflow or app.
const OTHER: i64 = 3;
/// The name GitHub keeps for a matrix job cancelled before it expanded.
const UNEXPANDED: &str = "drift (shard ${{ matrix.shard }})";

/// A completed check run of `suite`, started `second` seconds in.
fn on(suite: i64, name: &str, conclusion: &str, second: i64) -> CheckRun {
    let started_at = format!("2026-12-24T07:45:{second:02}Z");
    CheckRun {
        app: ACTIONS,
        suite,
        ..at(run(name, "completed", conclusion), &started_at, second)
    }
}

/// A commit whose first CI run was cancelled and replaced by a second,
/// which passed.
fn replaced() -> Vec<CheckRun> {
    vec![
        on(OLD, "lint", "cancelled", 1),
        on(OLD, UNEXPANDED, "cancelled", 2),
        on(OLD, "CI", "failure", 3),
        on(NEW, "lint", "success", 10),
        on(NEW, "drift (shard 0)", "success", 11),
        on(NEW, "CI", "success", 12),
    ]
}

/// `replaced()` with `extra` beside it.
fn replaced_and(extra: CheckRun) -> Vec<CheckRun> {
    let mut runs = replaced();
    runs.push(extra);
    runs
}

/// The check runs `latest` keeps of `runs`, each as name and conclusion.
fn kept(runs: &[CheckRun]) -> Vec<(&str, &str)> {
    latest(runs)
        .into_iter()
        .map(|r| (r.name.as_str(), r.conclusion.as_str()))
        .collect()
}

/// Asserts the gate requests changes on `runs` because of `check`.
fn assert_held_back_by(runs: Vec<CheckRun>, check: &str) {
    let r = decide(&input(approve(), runs)).unwrap().unwrap();

    assert_eq!(r.event, REQUEST_CHANGES, "{}", r.body);
    assert!(
        r.body.contains(&format!("- check `{check}`: ")),
        "{}",
        r.body
    );
}

#[test]
fn a_ci_run_is_replaced_once_a_newer_one_has_its_ci_check() {
    assert_eq!(replaced_suites(&replaced()), [OLD].into());

    let third = replaced_and(on(OTHER, "CI", "failure", 20));
    assert_eq!(replaced_suites(&third), [OLD, NEW].into());

    let running = [
        on(OLD, "CI", "failure", 3),
        CheckRun {
            status: "in_progress".into(),
            ..on(NEW, "CI", "", 12)
        },
    ];
    assert_eq!(replaced_suites(&running), [OLD].into());
}

#[test]
fn a_ci_run_is_not_replaced_without_a_newer_ci_check_of_its_app_in_another_suite() {
    let old = || on(OLD, "CI", "failure", 3);
    let other_app = CheckRun {
        app: 7,
        ..on(NEW, "CI", "success", 12)
    };
    for (name, runs) in [
        ("no check", vec![]),
        ("one CI run", green()),
        ("no CI check yet", vec![old(), on(NEW, "lint", "", 12)]),
        ("another app's CI check", vec![old(), other_app]),
        ("the same suite", vec![old(), on(OLD, "CI", "success", 12)]),
        (
            "a newer unknown suite",
            vec![old(), on(0, "CI", "success", 12)],
        ),
        (
            "an older unknown suite",
            vec![on(0, "CI", "failure", 1), old()],
        ),
    ] {
        assert!(replaced_suites(&runs).is_empty(), "{name}");
    }
}

#[test]
fn latest_leaves_out_what_a_replaced_ci_run_had_cancelled() {
    assert_eq!(
        kept(&replaced()),
        [
            ("CI", "success"),
            ("lint", "success"),
            ("drift (shard 0)", "success"),
        ]
    );
}

#[test]
fn latest_prefers_the_newest_ci_run_s_check_over_a_later_cancelled_one_of_a_replaced_run() {
    // A job that needs others starts late: the replaced run's can be
    // cancelled after the newest run's passed.
    let runs = replaced_and(on(OLD, "lint", "cancelled", 30));

    assert!(kept(&runs).contains(&("lint", "success")), "{runs:?}");
}

#[test]
fn decide_approves_a_head_whose_replaced_ci_run_was_cancelled_before_a_matrix_expanded() {
    let r = decide(&input(approve(), replaced())).unwrap().unwrap();

    assert_eq!(r.event, APPROVE, "{}", r.body);
}

#[test]
fn a_check_that_failed_only_in_the_replaced_ci_run_still_counts() {
    assert_held_back_by(
        replaced_and(on(OLD, "drift (shard 9)", "failure", 2)),
        "drift (shard 9)",
    );
}

#[test]
fn a_check_cancelled_in_the_newest_ci_run_still_counts() {
    // A job past its time limit ends cancelled, and so does a matrix
    // that never ran because the newest run itself was cancelled.
    for name in ["test", UNEXPANDED] {
        assert_held_back_by(replaced_and(on(NEW, name, "cancelled", 11)), name);
    }
}

#[test]
fn a_failing_check_of_another_suite_still_counts() {
    for conclusion in ["cancelled", "failure"] {
        assert_held_back_by(replaced_and(on(OTHER, "fuzz", conclusion, 2)), "fuzz");
    }
}

#[test]
fn the_older_ci_run_still_counts_while_the_newer_has_no_ci_check() {
    let runs: Vec<CheckRun> = replaced()
        .into_iter()
        .filter(|r| (r.suite, r.name.as_str()) != (NEW, "CI"))
        .collect();

    assert!(kept(&runs).contains(&(UNEXPANDED, "cancelled")), "{runs:?}");
    assert!(matches!(decide(&input(approve(), runs)), Err(Error::Ci(_))));
}

#[test]
fn a_ci_check_of_another_app_replaces_no_ci_run() {
    let mut runs = replaced();
    for r in runs.iter_mut().filter(|r| r.suite == NEW) {
        r.app = 7;
    }

    assert_held_back_by(runs, UNEXPANDED);
}

#[test]
fn a_check_run_reads_its_suite() {
    let runs = parse_check_runs(
        r#"{"name":"CI","suite":139265473006}
{"name":"CI","suite":null}
{"name":"CI"}"#,
    )
    .unwrap();

    assert_eq!(
        runs.iter().map(|r| r.suite).collect::<Vec<_>>(),
        [139_265_473_006, 0, 0]
    );
}
