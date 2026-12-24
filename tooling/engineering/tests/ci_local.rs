//! What `scripts/ci-local.sh` hands the gates it runs (ENG-27's local
//! runner), a temporary directory outside the checkout, as a CI
//! runner's is, and the release builds it made itself, and what it takes
//! from the unit coverage gate, the percentage it prints and the report
//! it writes. Each test runs the script in a scratch repository with a
//! gate list of its own.

#![allow(
    clippy::expect_used,
    reason = "a test's helpers expect: a failure is the assertion"
)]

use std::fs;
use std::path::Path;
use std::process::Command;

use testkit::TempDir;

/// Stands in for `cargo run -p coverage -- --crate NAME` as the unit
/// coverage gate: writes the crate's report, in which only line 3 of its
/// `lib.rs` has hits, and prints the tool's line amid other output.
const UNIT_COVERAGE: &str = "coverage-unit|fast|-|crate|mkdir -p target/coverage && \
    printf 'SF:%s\\nDA:1,0\\nDA:2,0\\nDA:3,1\\nend_of_record\\n' \
    \"$PWD/crates/{crate}/src/lib.rs\" > target/coverage/unit-{crate}.lcov && \
    echo 'test result: ok. 3 passed' && \
    echo '{crate}: 99.6% of its lines (3451/3464) run by its unit tests' && \
    echo '  crates/{crate}/src/lib.rs: 1-2'|=\n";

/// A scratch repository holding the scripts, `gates` and an untouched
/// crate `a`, and the `HOME` beside it.
fn scratch(gates: &str) -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    let repo = dir.path().join("repo");
    fs::create_dir_all(repo.join("scripts")).expect("scripts");
    fs::create_dir_all(repo.join("crates/a/src")).expect("crate");
    fs::create_dir(dir.path().join("home")).expect("home");
    for script in ["scripts/ci-local.sh", "scripts/uncovered-added.sh"] {
        fs::copy(testkit::repo_root().join(script), repo.join(script)).expect(script);
    }
    fs::write(repo.join("scripts/ci-gates.txt"), gates).expect("gates");
    fs::write(repo.join("Cargo.toml"), "[workspace]\n").expect("manifest");
    fs::write(
        repo.join("crates/a/Cargo.toml"),
        "[package]\nname = \"a\"\n",
    )
    .expect("package");
    fs::write(repo.join("crates/a/src/lib.rs"), "fn one() {}\n").expect("source");
    git(dir.path(), &["init", "--quiet"]);
    git(dir.path(), &["add", "scripts", "Cargo.toml", "crates"]);
    git(dir.path(), &["commit", "--quiet", "-m", "base"]);
    dir
}

/// [`scratch`], with lines 2 and 3 added to its crate `a` since the base.
fn scratch_with_touched_crate(gates: &str) -> TempDir {
    let dir = scratch(gates);
    fs::write(
        dir.path().join("repo/crates/a/src/lib.rs"),
        "fn one() {}\nfn two() {}\nfn three() {}\n",
    )
    .expect("change");
    dir
}

fn git(dir: &Path, args: &[&str]) {
    let done = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir.join("repo"))
        .env("HOME", dir.join("home"))
        .status()
        .expect("git runs");
    assert!(done.success(), "git {args:?}");
}

/// Runs the script and returns what it prints.
fn ci_local(dir: &Path) -> String {
    ci_local_from(dir, "exec bash \"$0\" \"$@\"")
}

/// Runs the script from the bash command `parent`, which gets the
/// script and its arguments as `$0` and `$@`, and returns what it prints.
fn ci_local_from(dir: &Path, parent: &str) -> String {
    let out = Command::new("bash")
        .args(["-c", parent, "scripts/ci-local.sh", "--base", "HEAD"])
        .current_dir(dir.join("repo"))
        .env("HOME", dir.join("home"))
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("PARINN_RELEASE_CORE")
        .env_remove("PARINN_CALIBRATE")
        .output()
        .expect("script runs");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// What the summary in `out` says beside `name` and its `state`, such as
/// `ran`; none when no line of it has both.
fn noted<'a>(out: &'a str, name: &str, state: &str) -> Option<&'a str> {
    let (_, summary) = out.split_once("ci-local: summary\n")?;
    summary.lines().find_map(|line| {
        let (named, rest) = line.trim_start().split_once(' ')?;
        let (is, note) = rest.trim_start().split_once(' ')?;
        (named == name && is == state).then(|| note.trim())
    })
}

#[test]
fn a_gate_gets_a_temporary_directory_outside_the_checkout_removed_afterwards() {
    let dir = scratch(
        "tmp|fast|-|ws|printf %s \"$TMPDIR\" > ../tmpdir && test -d \"$TMPDIR\" && \
         case \"$TMPDIR/\" in \"$PWD\"/*) exit 1 ;; esac|=\n",
    );

    ci_local(dir.path());

    let used = fs::read_to_string(dir.path().join("tmpdir")).expect("the gate ran");
    assert!(!Path::new(&used).exists(), "{used} was left behind");
}

#[test]
fn a_later_gate_is_pointed_at_the_release_builds_an_earlier_one_made() {
    let dir = scratch(
        "build|fast|-|ws|mkdir -p \"$CARGO_TARGET_DIR/release\" && \
         cd \"$CARGO_TARGET_DIR/release\" && touch parinn calibrate && \
         chmod +x parinn calibrate|=\n\
         use|fast|-|ws|test -x \"$PARINN_RELEASE_CORE\" && test -x \"$PARINN_CALIBRATE\"|=\n",
    );

    ci_local(dir.path());
}

/// Under an agent harness the core takes that harness's process for its
/// own (PRV-15), so a gate gets a process tree with none above it.
#[cfg(target_os = "linux")]
#[test]
fn a_gate_run_under_an_agent_harness_sees_no_harness_process_above_it() {
    let dir = scratch(
        "tree|fast|-|ws|p=$$; while [ \"$p\" -gt 0 ]; do \
         a=; read -r -d '' a < /proc/$p/cmdline; if [ \"$a\" = claude ]; then exit 1; fi; \
         p=$(sed 's/.*) . //' /proc/$p/stat); p=${p%% *}; done|=\n",
    );

    ci_local_from(
        dir.path(),
        "exec -a claude bash -c 'bash \"$0\" \"$@\"; exit $?' \"$0\" \"$@\"",
    );
}

#[test]
fn unit_coverage_runs_for_a_touched_crate_and_the_summary_shows_its_percentage() {
    let dir = scratch_with_touched_crate(UNIT_COVERAGE);

    let out = ci_local(dir.path());

    let note = noted(&out, "coverage-unit:a", "ran").expect("the gate ran for the crate");
    assert!(note.ends_with(" s lines 99.6%"), "{note:?} in {out}");
    let report = dir.path().join("repo/target/coverage/unit-a.lcov");
    assert!(report.is_file(), "{{crate}} did not become a: {out}");
}

#[test]
fn an_added_line_with_no_unit_hits_is_named_in_a_warning_that_fails_nothing() {
    let dir = scratch_with_touched_crate(UNIT_COVERAGE);

    let out = ci_local(dir.path());

    assert_eq!(
        noted(&out, "a", "WARNING"),
        Some(
            "CI also counts the integration and e2e layers; these added lines \
             are uncovered by the unit layer: crates/a/src/lib.rs:2"
        ),
        "{out}"
    );
}

#[test]
fn a_unit_coverage_report_an_earlier_run_left_is_not_read() {
    let dir = scratch_with_touched_crate(UNIT_COVERAGE);
    ci_local(dir.path());
    let gates = dir.path().join("repo/scripts/ci-gates.txt");
    fs::write(gates, "coverage-unit|fast|-|crate|true|=\n").expect("gates");

    let out = ci_local(dir.path());

    assert_eq!(
        noted(&out, "a", "WARNING"),
        Some("no unit coverage report, so the lines the diff adds were not checked"),
        "{out}"
    );
    let note = noted(&out, "coverage-unit:a", "ran").expect("the gate ran for the crate");
    assert!(note.ends_with(" s"), "{note:?} in {out}");
}

#[test]
fn another_crate_gate_leaves_a_unit_coverage_report_in_place() {
    let dir = scratch_with_touched_crate(&format!(
        "{UNIT_COVERAGE}later|fast|-|crate|test -f target/coverage/unit-{{crate}}.lcov|=\n"
    ));

    ci_local(dir.path());
}
