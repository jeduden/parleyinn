//! ENG-15: scripts/benchmark-gate.sh, which CI's benchmark job decides
//! with, over stand-in programs: it passes unsampled only when it finds
//! both sides' programs the same.

#![allow(
    clippy::expect_used,
    reason = "a test's helpers expect: a failure is the assertion"
)]

use std::fs;
use std::path::Path;
use std::process::Command;

use testkit::TempDir;

/// A benchmark program whose gate names a regression.
const REGRESSED: &str =
    "#!/bin/sh\necho report\necho 'benchmark: core_start_up regressed by 40%' >&2\nexit 1\n";

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().expect("a parent")).expect("directory");
    fs::write(path, text).expect("file");
}

/// Runs the script over `root` as the runner's directory: whether it
/// passed, what it printed and the job summary it wrote.
fn gate(root: &Path) -> (bool, String, String) {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/benchmark-gate.sh");
    let out = Command::new("bash")
        .arg(script)
        .env("RUNNER_TEMP", root)
        .env("GITHUB_WORKSPACE", root)
        .env("GITHUB_STEP_SUMMARY", root.join("summary"))
        .output()
        .expect("script runs");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        fs::read_to_string(root.join("summary")).unwrap_or_default(),
    )
}

#[test]
fn the_same_programs_pass_with_no_samples_and_the_summary_says_so() {
    let dir = TempDir::new().expect("temp dir");
    write(dir.path(), "suites/head/benchmark", REGRESSED);
    write(dir.path(), "suites/base/benchmark", REGRESSED);

    let (passed, _, summary) = gate(dir.path());

    assert!(passed);
    assert!(summary.contains("none was sampled"), "{summary}");
}

#[test]
fn different_programs_with_no_samples_fail() {
    let dir = TempDir::new().expect("temp dir");
    write(dir.path(), "suites/head/benchmark", REGRESSED);
    write(dir.path(), "suites/base/benchmark", "#!/bin/sh\n");
    write(dir.path(), "shards/benchmark-samples-0/identical", "");

    let (passed, _, summary) = gate(dir.path());

    assert!(!passed);
    assert_eq!(summary, "");
}

#[test]
fn different_programs_are_gated_on_their_samples_and_a_regression_is_named() {
    let dir = TempDir::new().expect("temp dir");
    write(dir.path(), "suites/head/benchmark", REGRESSED);
    write(dir.path(), "suites/base/benchmark", "#!/bin/sh\n");
    for side in ["head", "base"] {
        write(
            dir.path(),
            &format!("shards/benchmark-samples-0/{side}.samples"),
            "sample\n",
        );
    }

    let (passed, out, summary) = gate(dir.path());

    assert!(!passed);
    assert!(
        out.contains("::error title=benchmark gate::core_start_up regressed by 40%"),
        "{out}"
    );
    assert_eq!(summary, "report\n");
    let pooled = fs::read_to_string(dir.path().join("samples/head.samples")).expect("pooled");
    assert_eq!(pooled, "# stratum 0\nsample\n");
}

#[test]
fn different_programs_whose_samples_hold_pass_with_the_gate_s_report() {
    let dir = TempDir::new().expect("temp dir");
    write(
        dir.path(),
        "suites/head/benchmark",
        "#!/bin/sh\necho \"report $*\"\n",
    );
    write(dir.path(), "suites/base/benchmark", "#!/bin/sh\n");
    for side in ["head", "base"] {
        write(
            dir.path(),
            &format!("shards/benchmark-samples-0/{side}.samples"),
            "sample\n",
        );
    }

    let (passed, _, summary) = gate(dir.path());

    assert!(passed);
    let accepted = "base/tooling/benchmark/accepted.txt";
    assert!(
        summary.contains(&format!(
            "--accepted-on-base {}",
            dir.path().join(accepted).display()
        )),
        "{summary}"
    );
}

#[test]
fn a_base_with_no_suite_passes_with_a_warning() {
    let dir = TempDir::new().expect("temp dir");
    write(dir.path(), "suites/head/benchmark", REGRESSED);
    write(
        dir.path(),
        "shards/benchmark-samples-0/head.samples",
        "sample\n",
    );
    write(dir.path(), "shards/benchmark-samples-0/no-base", "");

    let (passed, out, _) = gate(dir.path());

    assert!(passed);
    assert!(
        out.contains("::warning::the base has no benchmark suite"),
        "{out}"
    );
}
