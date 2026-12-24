//! A commit two CI runs sit on, the newer of which replaced and
//! cancelled the older (ENG-21): `scripts/review-read-head.sh` hands the
//! review gate its check runs, and `scripts/pr-blockers.sh` names what
//! blocks its pull request, each run as a process over a stand-in for
//! `gh` that answers from a file, so GitHub is never asked.

#![cfg(target_os = "linux")]
#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output};

use serde_json::{Value, json};
use testkit::TempDir;

const HEAD: &str = "206b0a76a81abb510e53d87ef187e83b5aacbcbb";
const ACTIONS: i64 = 15_368;
/// The check suite of the replaced CI run, of the newest one and of
/// another workflow's run.
const OLD: i64 = 1;
const NEW: i64 = 2;
const OTHER: i64 = 3;
/// The name GitHub keeps for a matrix job cancelled before it expanded.
const UNEXPANDED: &str = "drift (shard ${{ matrix.shard }})";
/// What `pr-blockers.sh` says of a head with no completed CI check.
const NO_CI: &str = "no CI result on the head: CI still runs or never ran";
/// What it adds to a failing check while others still run.
const WAIT: &str = "checks still run on the head: a newer CI run may replace a failing one";

/// A `gh api` that answers each endpoint from `github.json`, keyed by
/// path without its query, through `--jq` when given, and fails on a
/// path the file does not hold.
const FAKE_GH: &str = r#"#!/bin/sh
here=${0%/*}
filter=.
while [ $# -gt 0 ]; do
  case "$1" in
    --jq) filter=$2; shift ;;
    repos/*) path=${1%%\?*} ;;
  esac
  shift
done
jq -ce --arg path "$path" '.[$path]' "$here/github.json" > "$here/answer.json" || exit 1
jq -rc "$filter" "$here/answer.json"
"#;

/// A check run of `suite` as GitHub lists it, started `second` seconds
/// in, `completed` unless `conclusion` is `null`.
fn check(suite: i64, name: &str, conclusion: &Value, second: i64) -> Value {
    json!({
        "id": second,
        "name": name,
        "status": if conclusion.is_null() { "in_progress" } else { "completed" },
        "conclusion": conclusion,
        "started_at": format!("2026-12-24T07:45:{second:02}Z"),
        "check_suite": {"id": suite},
        "app": {"id": ACTIONS},
    })
}

/// The cancelled run's checks beside those of the newest, which passed,
/// newest first, as GitHub lists them.
fn replaced() -> Vec<Value> {
    vec![
        check(NEW, "CI", &json!("success"), 12),
        check(NEW, "drift (shard 0)", &json!("success"), 11),
        check(NEW, "lint", &json!("success"), 10),
        check(OLD, "CI", &json!("failure"), 3),
        check(OLD, UNEXPANDED, &json!("cancelled"), 2),
        check(OLD, "lint", &json!("cancelled"), 1),
    ]
}

/// `replaced()` with `extra` beside it.
fn replaced_and(extra: Value) -> Vec<Value> {
    let mut checks = replaced();
    checks.push(extra);
    checks
}

/// Runs `script` with `args` where GitHub holds `checks` on the head of
/// pull request 1. Gives what it printed and the directory it ran in.
fn run(script: &str, args: &[&str], checks: &[Value]) -> (Output, TempDir) {
    let dir = TempDir::new().unwrap();
    let github = json!({
        "repos/o/r/pulls/1": {"head": {"sha": HEAD}, "mergeable_state": "blocked"},
        "repos/o/r/pulls/1/commits": [
            {"sha": HEAD, "commit": {"message": "m", "verification": {"verified": true}}},
        ],
        format!("repos/o/r/commits/{HEAD}/check-runs"): {"check_runs": checks},
    });
    fs::write(dir.path().join("github.json"), github.to_string()).unwrap();
    let gh = dir.path().join("gh");
    fs::write(&gh, FAKE_GH).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var("PATH").unwrap();
    let mut command = Command::new("bash");
    let out = testkit::isolate(&mut command, dir.path())
        .arg(testkit::repo_root().join("scripts").join(script))
        .args(args)
        .env("PATH", format!("{}:{path}", dir.path().display()))
        .env("REPO", "o/r")
        .env("PULL", "1")
        .env("HEAD_SHA", HEAD)
        .env("GH_TOKEN", "none")
        .output()
        .unwrap();

    (out, dir)
}

/// The exit code of `pr-blockers.sh 1` over `checks` and what it says.
fn blockers(checks: &[Value]) -> (Option<i32>, String) {
    let (out, _dir) = run("pr-blockers.sh", &["1"], checks);
    assert!(out.stderr.is_empty(), "{out:?}");

    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

/// The event of the review the gate posts over `checks`, read as the
/// review workflow reads them.
fn gate_event(checks: &[Value]) -> String {
    let (out, dir) = run("review-read-head.sh", &[], checks);
    assert!(out.status.success(), "{out:?}");
    let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
    let input = review_gate::Input {
        outcome: review_gate::ReviewOutcome {
            verdict: review_gate::APPROVE_VERDICT.to_owned(),
            summary: "s".to_owned(),
            ..review_gate::ReviewOutcome::default()
        },
        reviewed: HEAD.to_owned(),
        head: read("head.txt").trim().to_owned(),
        check_runs: review_gate::parse_check_runs(&read("check-runs.jsonl")).unwrap(),
        ..review_gate::Input::default()
    };

    review_gate::decide(&input).unwrap().unwrap().event
}

#[test]
fn the_gate_approves_a_head_whose_cancelled_ci_run_was_replaced() {
    assert_eq!(gate_event(&replaced()), review_gate::APPROVE);
}

#[test]
fn the_gate_reads_a_check_cancelled_in_the_newest_ci_run() {
    let checks = replaced_and(check(NEW, "test", &json!("cancelled"), 11));

    assert_eq!(gate_event(&checks), review_gate::REQUEST_CHANGES);
}

#[test]
fn a_replaced_ci_run_blocks_no_pull_request() {
    let (code, said) = blockers(&replaced());

    assert_eq!(
        (code, said.as_str()),
        (
            Some(0),
            "no blocker found besides review (mergeable_state: blocked)\n"
        )
    );
}

#[test]
fn a_check_cancelled_in_the_newest_ci_run_blocks() {
    let mut checks = replaced_and(check(NEW, "test", &json!("cancelled"), 11));
    checks[0] = check(NEW, "CI", &json!("failure"), 12);

    let (code, said) = blockers(&checks);

    assert_eq!(
        (code, said.as_str()),
        (Some(1), "failing check: CI\nfailing check: test\n")
    );
}

#[test]
fn a_check_that_failed_only_in_the_replaced_ci_run_blocks() {
    let (code, said) = blockers(&replaced_and(check(
        OLD,
        "drift (shard 9)",
        &json!("failure"),
        2,
    )));

    assert_eq!(
        (code, said.as_str()),
        (Some(1), "failing check: drift (shard 9)\n")
    );
}

#[test]
fn a_check_cancelled_in_another_workflow_blocks() {
    let (code, said) = blockers(&replaced_and(check(OTHER, "fuzz", &json!("cancelled"), 2)));

    assert_eq!((code, said.as_str()), (Some(1), "failing check: fuzz\n"));
}

#[test]
fn a_head_with_no_completed_ci_check_blocks() {
    let lint = check(NEW, "lint", &json!("success"), 10);
    let mut rerun = replaced();
    rerun[0] = check(NEW, "CI", &Value::Null, 12);
    for (name, checks) in [
        ("no check at all", vec![]),
        ("CI still runs", vec![lint]),
        ("the newest CI check still runs", rerun),
    ] {
        assert_eq!(blockers(&checks), (Some(1), format!("{NO_CI}\n")), "{name}");
    }
}

#[test]
fn the_older_ci_run_blocks_while_the_newer_has_no_ci_check() {
    let (code, said) = blockers(&replaced()[1..]);

    assert_eq!(code, Some(1));
    assert_eq!(
        said,
        format!("failing check: CI\nfailing check: {UNEXPANDED}\n")
    );
}

#[test]
fn a_head_whose_checks_still_run_says_to_wait_before_fixing_one() {
    let mut checks = replaced()[1..].to_vec();
    checks[0] = check(NEW, "drift (shard 0)", &Value::Null, 11);

    let (code, said) = blockers(&checks);

    assert_eq!(code, Some(1));
    assert!(said.ends_with(&format!("{WAIT}\n")), "{said}");
}

#[test]
fn a_check_ended_in_any_way_the_gate_refuses_blocks() {
    for conclusion in ["stale", "action_required", "startup_failure"] {
        let checks = replaced_and(check(NEW, "test", &json!(conclusion), 11));

        assert_eq!(
            blockers(&checks),
            (Some(1), "failing check: test\n".to_owned()),
            "{conclusion}"
        );
        assert_eq!(gate_event(&checks), review_gate::REQUEST_CHANGES);
    }
    for conclusion in ["neutral", "skipped"] {
        let checks = replaced_and(check(NEW, "test", &json!(conclusion), 11));

        assert_eq!(blockers(&checks).0, Some(0), "{conclusion}");
        assert_eq!(gate_event(&checks), review_gate::APPROVE);
    }
}

#[test]
fn a_check_of_an_unknown_suite_is_left_out_by_no_replaced_ci_run() {
    let mut fuzz = check(OLD, "fuzz", &json!("cancelled"), 2);
    let mut ci = check(OLD, "CI", &json!("failure"), 2);
    fuzz["check_suite"]["id"] = Value::Null;
    ci["check_suite"]["id"] = Value::Null;
    let mut checks = replaced_and(fuzz);
    checks.push(ci);

    assert_eq!(
        blockers(&checks),
        (Some(1), "failing check: fuzz\n".to_owned())
    );
}

#[test]
fn a_ci_check_of_another_app_replaces_no_ci_run() {
    let mut checks = replaced();
    for c in checks.iter_mut().filter(|c| c["check_suite"]["id"] == NEW) {
        c["app"]["id"] = json!(7);
    }

    let (code, said) = blockers(&checks);

    assert_eq!(
        (code, said),
        (Some(1), format!("failing check: {UNEXPANDED}\n"))
    );
    assert_eq!(gate_event(&checks), review_gate::REQUEST_CHANGES);
}
