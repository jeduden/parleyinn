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

use coverage::cli::OUT_DIR;
use coverage::measure::crate_file_name;
use coverage::report::{Row, unit_line};
use testkit::TempDir;

/// Stands in for `cargo run -p coverage -- --crate NAME` as the unit
/// coverage gate: writes the crate's report, in which only line 3 of its
/// `lib.rs` has hits, and prints the tool's line amid other output, at
/// 99.6% for the crate `a` and 50.0% for any other. The tool itself words
/// the line and names the file, so a change to either that
/// `scripts/ci-local.sh` does not follow fails here.
fn unit_coverage_gate() -> String {
    let line = |ran| {
        unit_line(&Row {
            name: "{crate}".into(),
            own_lines: 3464,
            by_layer: [ran, 0, 0],
            ..Row::default()
        })
    };
    format!(
        "coverage-unit|fast|-|crate|mkdir -p {OUT_DIR} && \
         printf 'SF:%s\\nDA:1,0\\nDA:2,0\\nDA:3,1\\nend_of_record\\n' \
         \"$PWD/crates/{{crate}}/src/lib.rs\" > {} && \
         echo 'test result: ok. 3 passed' && \
         case {{crate}} in a) echo '{}' ;; *) echo '{}' ;; esac && \
         echo '  crates/{{crate}}/src/lib.rs: 1-2'|=\n",
        unit_coverage_report("{crate}"),
        line(3451),
        line(1732)
    )
}

/// The path the unit coverage gate writes the report of the crate `name`
/// to, from the repository's root.
fn unit_coverage_report(name: &str) -> String {
    format!("{OUT_DIR}/{}", crate_file_name(name))
}

/// A scratch repository holding the scripts, `gates` and the untouched
/// crates `a` and `b`, and the `HOME` beside it.
fn scratch(gates: &str) -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    let repo = dir.path().join("repo");
    fs::create_dir_all(repo.join("scripts")).expect("scripts");
    fs::create_dir(dir.path().join("home")).expect("home");
    for script in ["scripts/ci-local.sh", "scripts/uncovered-added.sh"] {
        fs::copy(testkit::repo_root().join(script), repo.join(script)).expect(script);
    }
    fs::write(repo.join("scripts/ci-gates.txt"), gates).expect("gates");
    fs::write(repo.join("Cargo.toml"), "[workspace]\n").expect("manifest");
    for name in ["a", "b"] {
        let krate = repo.join("crates").join(name);
        fs::create_dir_all(krate.join("src")).expect("crate");
        let package = format!("[package]\nname = \"{name}\"\n");
        fs::write(krate.join("Cargo.toml"), package).expect("package");
        fs::write(krate.join("src/lib.rs"), "fn one() {}\n").expect("source");
    }
    git(dir.path(), &["init", "--quiet"]);
    git(dir.path(), &["add", "scripts", "Cargo.toml", "crates"]);
    git(dir.path(), &["commit", "--quiet", "-m", "base"]);
    dir
}

/// [`scratch`], with lines 2 and 3 added to each of `touched` since the
/// base.
fn scratch_with_touched_crates(gates: &str, touched: &[&str]) -> TempDir {
    let dir = scratch(gates);
    for name in touched {
        fs::write(
            dir.path().join(format!("repo/crates/{name}/src/lib.rs")),
            "fn one() {}\nfn two() {}\nfn three() {}\n",
        )
        .expect("change");
    }
    dir
}

/// `program`, to run in the scratch repository under `dir` with the
/// `HOME` beside it and a `PARINN_HOME` inside that, and without the
/// variables by which a git hook points git at the checkout it runs in
/// (ENG-14).
fn in_scratch(dir: &Path, program: &str) -> Command {
    let mut command = Command::new(program);
    testkit::isolate(&mut command, &dir.join("home"))
        .current_dir(dir.join("repo"))
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_WORK_TREE");
    command
}

fn git(dir: &Path, args: &[&str]) {
    let done = in_scratch(dir, "git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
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
    let out = in_scratch(dir, "bash")
        .args(["-c", parent, "scripts/ci-local.sh", "--base", "HEAD"])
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

/// Runs the test `name` of this executable in a process of its own, with
/// `variables` set there, and returns what it prints.
fn rerun(name: &str, variables: &[(&str, &Path)]) -> String {
    let out = Command::new(std::env::current_exe().expect("this test executable"))
        .args(["--exact", name])
        .envs(variables.iter().copied())
        .output()
        .expect("the test runs");
    String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
}

/// A git hook starts what it runs with variables that point git at the
/// hook's own checkout, which no test may change (ENG-14). Here a decoy
/// repository stands in for that checkout, and a test that runs both git
/// and the script is run with those variables set.
#[test]
fn under_a_git_hook_these_tests_leave_its_checkout_alone() {
    let decoy = TempDir::new().expect("temp dir");
    let checkout = decoy.path().join("repo");
    fs::create_dir(&checkout).expect("checkout");
    git(decoy.path(), &["init", "--quiet"]);
    let git_dir = checkout.join(".git");
    let index = git_dir.join("index");

    let printed = rerun(
        "an_added_line_with_no_unit_hits_is_named_in_a_warning_that_fails_nothing",
        &[
            ("GIT_DIR", &git_dir),
            ("GIT_INDEX_FILE", &index),
            ("GIT_WORK_TREE", &checkout),
        ],
    );

    assert!(!index.exists(), "git add wrote to the decoy's index");
    assert!(printed.contains("test result: ok. 1 passed"), "{printed}");
}

#[test]
fn a_gate_gets_a_parinn_home_inside_the_scratch_home() {
    let dir = scratch("home|fast|-|ws|printf %s \"$PARINN_HOME\" > ../parinn-home|=\n");

    ci_local(dir.path());

    let used = fs::read_to_string(dir.path().join("parinn-home")).expect("the gate ran");
    assert_eq!(Path::new(&used), dir.path().join("home/.parinn"));
}

#[test]
fn a_parinn_home_set_for_these_tests_reaches_no_gate() {
    let other = TempDir::new().expect("temp dir");

    let printed = rerun(
        "a_gate_gets_a_parinn_home_inside_the_scratch_home",
        &[("PARINN_HOME", other.path())],
    );

    assert!(printed.contains("test result: ok. 1 passed"), "{printed}");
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
    let dir = scratch_with_touched_crates(&unit_coverage_gate(), &["a"]);

    let out = ci_local(dir.path());

    let note = noted(&out, "coverage-unit:a", "ran").expect("the gate ran for the crate");
    assert!(note.ends_with(" s lines 99.6%"), "{note:?} in {out}");
    let report = dir.path().join("repo").join(unit_coverage_report("a"));
    assert!(report.is_file(), "{{crate}} did not become a: {out}");
}

#[test]
fn an_added_line_with_no_unit_hits_is_named_in_a_warning_that_fails_nothing() {
    let dir = scratch_with_touched_crates(&unit_coverage_gate(), &["a"]);

    let out = ci_local(dir.path());

    assert_eq!(
        noted(&out, "a", "WARNING"),
        Some(
            "CI also counts other crates' unit tests and the integration and e2e \
             layers; these added lines are uncovered by the crate's own unit \
             tests: crates/a/src/lib.rs:2"
        ),
        "{out}"
    );
}

#[test]
fn each_touched_crate_gets_its_own_percentage_and_its_own_warning() {
    let dir = scratch_with_touched_crates(&unit_coverage_gate(), &["a", "b"]);

    let out = ci_local(dir.path());

    for (name, percentage) in [("a", "99.6%"), ("b", "50.0%")] {
        let ran = noted(&out, &format!("coverage-unit:{name}"), "ran").unwrap_or_default();
        assert!(
            ran.ends_with(&format!(" s lines {percentage}")),
            "{name}: {out}"
        );
        let warning = noted(&out, name, "WARNING").unwrap_or_default();
        assert!(
            warning.ends_with(&format!(" tests: crates/{name}/src/lib.rs:2")),
            "{name}: {out}"
        );
    }
}

#[test]
fn a_stale_unit_coverage_report_is_not_read() {
    let dir = scratch_with_touched_crates(&unit_coverage_gate(), &["a"]);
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
    let gates = format!(
        "{}later|fast|-|crate|test -f {}|=\n",
        unit_coverage_gate(),
        unit_coverage_report("{crate}")
    );
    let dir = scratch_with_touched_crates(&gates, &["a"]);

    ci_local(dir.path());
}
