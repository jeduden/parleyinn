//! The `benchmark` executable as the CI job runs it: `run` samples the
//! suite against a core executable, and `gate` decides from two samples
//! files, failing naming the benchmark that regressed.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

use std::env;
use std::fs;
use std::process::{Command, Output};

use testkit::TempDir;

fn benchmark(dir: &TempDir, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_benchmark"))
        .current_dir(dir.path())
        .args(args)
        .output()
        .unwrap()
}

/// The core's stand-in: it exits 0 whatever it is started with, prints
/// a plan when asked for one, makes its ParleyInn home as it ingests,
/// prints a room id for a room created, names a run seat in its start
/// marker as an MCP server, and records the text of each pin added in
/// its ParleyInn home, printing its address. A hook prints those texts,
/// so a restore block's sample finds them only in a copy of the home
/// they were recorded in.
const STAND_IN: &str = r#"#!/bin/sh
[ "$1" = result-receipt ] && printf '%s' '{"checks":[{"command":"x"}]}'
pins="$PARINN_HOME/pins"
case "$1 $2" in
ingest*) mkdir -p "$PARINN_HOME" ;;
"pin add") [ "$3" != --room ] || shift 2; mkdir -p "$PARINN_HOME" && echo "$3" >> "$pins" && echo "pinned at ab:$(wc -l < "$pins")" ;;
"room create") printf '%064d\n' 1 ;;
mcp*) mkdir -p "$PARINN_HOME/mcp" && echo 'run-seat writer ab' > "$PARINN_HOME/mcp/1"; cat ;;
hook*) [ ! -f "$pins" ] || cat "$pins" ;;
esac
exit 0
"#;

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// `n` samples of the core's start-up near `ns`.
fn samples(ns: u64, n: u64) -> String {
    (0..n).fold(String::from("# benchmark nanoseconds\n"), |out, i| {
        format!("{out}core_start_up {}\n", ns + i % 7)
    })
}

/// A script stands in for the core: whatever `run` starts it with, it
/// exits 0, asked to plan a list of checks it prints a plan, and it
/// keeps the pins added to its home.
#[cfg(unix)]
#[test]
fn run_samples_the_suite_against_the_core_it_is_given() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let core = dir.path().join("parinn");
    fs::write(&core, STAND_IN).unwrap();
    fs::set_permissions(&core, fs::Permissions::from_mode(0o755)).unwrap();

    let out = benchmark(
        &dir,
        &["run", "--core", core.to_str().unwrap(), "--samples", "3"],
    );

    assert!(out.status.success(), "{}", text(&out.stderr));
    let samples = text(&out.stdout);
    assert!(
        samples.starts_with("# benchmark nanoseconds\n"),
        "{samples}"
    );
    for name in [
        "core_start_up ",
        "ingest_transcript ",
        "hook_session_start_restore_block ",
        "hook_session_start_joined_rooms ",
        "hook_session_start_many_runs ",
        "hook_user_prompt_submit_many_runs ",
    ] {
        let taken = samples.lines().filter(|l| l.starts_with(name)).count();
        assert_eq!(taken, 3, "{name}");
    }
}

#[test]
fn run_fails_naming_the_benchmark_the_core_cannot_start_and_exits_2_on_bad_usage() {
    let dir = TempDir::new().unwrap();

    let out = benchmark(&dir, &["run", "--core", "/no/such/parinn"]);

    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).starts_with("benchmark: core_start_up: start /no/such/parinn: "),
        "{}",
        text(&out.stderr)
    );

    let out = benchmark(&dir, &["gate"]);

    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("usage: benchmark run"));
}

/// Gates `head_ns` against a base of 800 µs, thirty samples a side.
fn gate(dir: &TempDir, head_ns: u64) -> Output {
    fs::write(dir.path().join("base.samples"), samples(800_000, 30)).unwrap();
    fs::write(dir.path().join("head.samples"), samples(head_ns, 30)).unwrap();
    benchmark(
        dir,
        &["gate", "--base", "base.samples", "--head", "head.samples"],
    )
}

#[test]
fn gate_passes_within_the_threshold_and_fails_naming_the_benchmark_beyond_it() {
    let dir = TempDir::new().unwrap();

    let within = gate(&dir, 840_000);

    assert!(within.status.success(), "{}", text(&within.stderr));
    assert!(text(&within.stdout).ends_with("| within the threshold |\n"));

    let regressed = gate(&dir, 960_000);

    assert_eq!(regressed.status.code(), Some(1));
    assert!(text(&regressed.stdout).contains("| core_start_up | 800.0 µs | 960.0 µs | +20.0% |"));
    assert!(
        text(&regressed.stderr).starts_with("benchmark: core_start_up regressed by 20.0%"),
        "{}",
        text(&regressed.stderr)
    );
}
