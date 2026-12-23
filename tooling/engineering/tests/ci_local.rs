//! What `scripts/ci-local.sh` hands the gates it runs (ENG-27's local
//! runner): a temporary directory outside the checkout, as a CI
//! runner's is, and the release builds it made itself. Each test runs
//! the script in a scratch repository with a gate list of its own.

#![allow(
    clippy::expect_used,
    reason = "a test's helpers expect: a failure is the assertion"
)]

use std::fs;
use std::path::Path;
use std::process::Command;

use testkit::TempDir;

/// A scratch repository holding the script and `gates`, and the `HOME`
/// beside it.
fn scratch(gates: &str) -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    let repo = dir.path().join("repo");
    fs::create_dir_all(repo.join("scripts")).expect("scripts");
    fs::create_dir(dir.path().join("home")).expect("home");
    fs::copy(
        testkit::repo_root().join("scripts/ci-local.sh"),
        repo.join("scripts/ci-local.sh"),
    )
    .expect("script");
    fs::write(repo.join("scripts/ci-gates.txt"), gates).expect("gates");
    fs::write(repo.join("Cargo.toml"), "[workspace]\n").expect("manifest");
    git(dir.path(), &["init", "--quiet"]);
    git(dir.path(), &["add", "scripts", "Cargo.toml"]);
    git(dir.path(), &["commit", "--quiet", "-m", "base"]);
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

fn ci_local(dir: &Path) {
    ci_local_from(dir, "exec bash \"$0\" \"$@\"");
}

/// Runs the script from the bash command `parent`, which gets the
/// script and its arguments as `$0` and `$@`.
fn ci_local_from(dir: &Path, parent: &str) {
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
