//! The `coverage` executable as CI and `scripts/ci-local.sh` run it,
//! short of a real measurement: its command line, and the measurement of
//! one crate with a stand-in for cargo.

#![allow(
    clippy::panic,
    reason = "a test's helpers panic: a failure is the assertion"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use coverage::cli::OUT_DIR;
use coverage::measure::crate_file_name;

fn coverage(args: &[&str], cargo: &str) -> Output {
    let home = testkit::TempDir::new().unwrap_or_else(|e| panic!("temp dir: {e}"));
    coverage_in(home.path(), args, cargo)
}

/// Runs the executable with `home` as its home and working directory,
/// and `cargo` as the program it takes for cargo.
fn coverage_in(home: &Path, args: &[&str], cargo: &str) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_coverage"));
    command
        .args(args)
        .env("CARGO", cargo)
        .env_remove("GITHUB_STEP_SUMMARY")
        .env_remove("GITHUB_ACTIONS")
        .env_remove(coverage::MEASURING);
    testkit::isolate(&mut command, home)
        .output()
        .unwrap_or_else(|e| panic!("run coverage: {e}"))
}

/// Stands in for cargo when the tool runs `sh` in its place: `sh
/// metadata ...` and `sh llvm-cov ...` read the two scripts this writes
/// to `home`, the working directory. Their workspace has one crate, `a`,
/// with a unit floor of `floor`; its unit tests pass and `report` is
/// their lcov. Any other llvm-cov command fails. That cargo-llvm-cov
/// takes these arguments shows where `scripts/ci-local.sh` runs it on a
/// touched crate; CI's unit layer gives it the same ones but `-p`.
fn stand_in_for_cargo(home: &Path, floor: u8, report: &str) {
    let root = home.display();
    let metadata = format!(
        r#"printf %s '{{
  "workspace_root": "{root}",
  "packages": [{{"name": "a", "manifest_path": "{root}/crates/a/Cargo.toml", "targets": []}}],
  "metadata": {{"coverage": {{"floors": {{"unit": {floor}}}}}}}
}}'
"#
    );
    let llvm_cov = format!(
        r#"case "$*" in
  'clean --workspace') ;;
  '--no-report -p a --locked --lib --bins') echo 'test result: ok. 1 passed' ;;
  'report --lcov -p a') printf %s '{report}' ;;
  *) exit 9 ;;
esac
"#
    );
    for (name, script) in [("metadata", metadata), ("llvm-cov", llvm_cov)] {
        fs::write(home.join(name), script).unwrap_or_else(|e| panic!("write {name}: {e}"));
    }
}

#[test]
fn the_executable_explains_itself() {
    let out = coverage(&["--help"], "cargo");

    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("usage: coverage"));
}

#[test]
fn the_executable_exits_2_on_a_wrong_command_line() {
    let out = coverage(&["--bogus"], "cargo");

    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unexpected argument"));
}

#[test]
fn the_executable_exits_1_when_cargo_cannot_run() {
    let out = coverage(&[], "/nonexistent/cargo");

    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).starts_with("coverage: run cargo metadata"));
}

#[test]
fn the_executable_holds_one_crate_s_own_unit_tests_to_its_unit_floor() {
    let missed = "coverage: a is at 50.0% of its lines (1/2) in its own unit tests, want 99%; \
                  CI also counts the lines another crate's unit tests run\n";
    for (floor, code, stderr) in [(50, 0, ""), (99, 1, missed)] {
        let home = testkit::TempDir::new().unwrap();
        let report = format!(
            "SF:{}/crates/a/src/lib.rs\nFN:1,f\nDA:1,1\nDA:2,0\nend_of_record\n",
            home.path().display()
        );
        stand_in_for_cargo(home.path(), floor, &report);

        let out = coverage_in(home.path(), &["--crate", "a"], "sh");

        assert_eq!(String::from_utf8_lossy(&out.stderr), stderr);
        assert_eq!(out.status.code(), Some(code));
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            concat!(
                "test result: ok. 1 passed\n",
                "a: 50.0% of its lines (1/2) run by its unit tests\n",
                "  crates/a/src/lib.rs: 2\n",
            )
        );
        let written = home.path().join(OUT_DIR).join(crate_file_name("a"));
        assert_eq!(fs::read_to_string(written).unwrap(), report);
    }
}

#[test]
fn the_executable_leaves_a_partial_profile_out_and_warns_of_it() {
    let home = testkit::TempDir::new().unwrap();
    let report = format!(
        "SF:{}/crates/a/src/lib.rs\nDA:1,1\nend_of_record\n",
        home.path().display()
    );
    stand_in_for_cargo(home.path(), 99, &report);
    let script = home.path().join("llvm-cov");
    let strict = fs::read_to_string(&script).unwrap();
    let partial = strict.replace(
        "  'report --lcov -p a')",
        "  'report --lcov -p a') exit 1 ;;
  'report --lcov -p a --failure-mode all')
    echo 'warning: /t/a-1-2_0.profraw: invalid (file header is corrupt)' >&2;",
    );
    fs::write(&script, partial).unwrap();

    let out = coverage_in(home.path(), &["--crate", "a"], "sh");

    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "coverage: left out 1 profile cut short: a-1-2_0; a program killed while it exits \
         leaves one, and the lines only it ran count as missed\n"
    );
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn the_executable_refuses_to_measure_inside_a_measurement() {
    let home = testkit::TempDir::new().unwrap_or_else(|e| panic!("temp dir: {e}"));
    let mut command = Command::new(env!("CARGO_BIN_EXE_coverage"));
    command.env(coverage::MEASURING, "1");

    let out = testkit::isolate(&mut command, home.path())
        .output()
        .unwrap_or_else(|e| panic!("run coverage: {e}"));

    assert_eq!(out.status.code(), Some(2));
}
