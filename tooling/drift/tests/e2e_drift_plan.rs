//! `drift-plan` as CI's drift-plan job runs it, in the checkout.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

use std::process::{Command, Output};

fn drift_plan(since: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_drift-plan"))
        .current_dir(testkit::repo_root())
        .env("DRIFT_SINCE", since)
        .output()
        .unwrap()
}

#[test]
fn drift_plan_prints_every_shard_without_a_base_and_one_for_no_change() {
    let full = drift_plan("");
    let none = drift_plan("HEAD");

    assert!(full.status.success());
    assert!(String::from_utf8_lossy(&full.stdout).ends_with(",23]\nfull=true\n"));
    assert!(none.status.success());
    assert_eq!(
        String::from_utf8_lossy(&none.stdout),
        "shards=[0]\nfull=false\n"
    );
}

#[test]
fn drift_plan_fails_on_a_base_git_does_not_know() {
    let out = drift_plan("no-such-revision");

    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
}
