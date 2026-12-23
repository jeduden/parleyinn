//! The drift suite (ENG-27). It copies the checkout into one work
//! directory, proves the unedited copy passes every registered check,
//! then injects each case into a fresh copy at the same path and
//! requires its check to fail with the case's message. File times are
//! kept, and every check builds into one target directory beside the
//! copy, so cargo compiles once and reuses the build for every case; a
//! file an earlier case changed keeps the time it was restored at, so
//! cargo rebuilds whatever it built from the injected text.
//!
//! It needs mdsmith and taplo on PATH, so its tests are ignored by
//! default; CI's drift jobs run them with `--ignored`, each one shard
//! of the cases named by `DRIFT_SHARD=i/n`, so the suite fits a job's
//! budget. Unset, one run holds every case. `DRIFT_TOUCHING`, the
//! changed files one path a line, keeps the cases that inject one of
//! them, which is how `scripts/ci-local.sh` runs the suite.
//! `DRIFT_SINCE`, a git revision, keeps before sharding the cases the
//! change since it can affect, which is how a pull request's jobs run
//! it; unset or empty keeps every case.
//! `DRIFT_TARGET_DIR` names a directory the build target lives in
//! instead of the work directory's sibling, so CI restores it between
//! runs and a shard compiles no dependency again. `DRIFT_WORK_DIR`
//! names the work directory instead of a temporary one; the suite
//! replaces whatever it holds. rustc reuses an incremental build only
//! from the directory it was made in, so CI keeps the copy at one path
//! and a shard recompiles the workspace's crates from the build it
//! restored. Each step's line, with its time, goes straight to stderr:
//! the test harness holds what a test prints until it ends, and a job
//! cut off at its deadline would lose it, so CI's log shows which case
//! ran slow.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use drift::{Case, Check, apply, build_core, cases, select_since, shard, touching};
use testkit::TempDir;

/// Bounds one check; a run of one test target takes seconds once the
/// first build is done.
const RUN_TIMEOUT: Duration = Duration::from_secs(600);

/// How often a running check is polled.
const POLL: Duration = Duration::from_millis(100);

/// Proves the unedited copy passes every registered check, then
/// injects each case and requires its check to fail with its message.
/// One test, so every check builds into the one target directory in
/// turn rather than two copies compiling side by side.
#[test]
#[ignore = "needs mdsmith and taplo on PATH; CI's drift job runs it"]
fn every_drift_is_caught() {
    let tmp = TempDir::new().unwrap();
    let work = std::env::var_os("DRIFT_WORK_DIR")
        .map_or_else(|| tmp.path().join("work"), std::path::PathBuf::from);
    let target = std::env::var_os("DRIFT_TARGET_DIR")
        .map_or_else(|| tmp.path().join("target"), std::path::PathBuf::from);

    let spec = std::env::var("DRIFT_SHARD").ok();
    let selected = match this_run(spec.as_deref()) {
        Ok(selected) => selected,
        Err(nothing) => {
            report(&nothing);
            return;
        }
    };
    let total = selected.len();
    let of = spec
        .as_deref()
        .map_or(String::new(), |spec| format!(" in shard {spec}"));
    report(&format!("{total} cases{of}"));

    sync_copy(&testkit::repo_root(), &work);
    let start = Instant::now();
    let (ok, out) = run(&work, &target, &build_core());
    assert!(ok, "the development core does not build:\n{out}");
    report(&format!("the development core builds in {}", took(start)));
    let checks: BTreeSet<Check> = selected.iter().map(|c| c.check.clone()).collect();
    for check in checks {
        let start = Instant::now();
        let (ok, out) = run(&work, &target, &check);
        assert!(ok, "{check} fails on the unedited copy:\n{out}");
        report(&format!("{check} passes unedited in {}", took(start)));
    }

    let mut problems = Vec::new();
    let mut injected: Option<&'static str> = None;
    let mut restored: BTreeMap<&'static str, SystemTime> = BTreeMap::new();
    for (at, c) in selected.into_iter().enumerate() {
        let case = format!("case {} of {total}", at + 1);
        report(&format!("{case}: {} ({})", c.name, c.guards));
        let start = Instant::now();
        sync_copy(&testkit::repo_root(), &work);
        // The copy restores each file an earlier case changed with its
        // original time, older than the builds that case made from the
        // injected text, which cargo would read as unchanged. Such a
        // file keeps the time it was last restored at instead: a build
        // made before then is stale, and cargo rebuilds it from the
        // restored source when a later check of any target needs it.
        if let Some(file) = injected.replace(c.injection.edited()) {
            restored.insert(file, SystemTime::now());
        }
        for (file, time) in &restored {
            mark(&work.join(file), *time);
        }
        apply(&work, &c.injection).unwrap();

        let (ok, out) = run(&work, &target, &c.check);
        let outcome = match (c.known_gap, ok) {
            (true, true) => "is a known gap, not yet caught",
            (true, false) => {
                problems.push(format!(
                    "known gap {:?} is caught now: drop known_gap from the case",
                    c.name
                ));
                "is a known gap caught now"
            }
            (false, true) => {
                problems.push(format!("drift {:?} went uncaught by {}", c.name, c.guards));
                "went uncaught"
            }
            (false, false) if !out.contains(c.want) => {
                problems.push(format!(
                    "{} failed on {:?}, but not with {:?}:\n{out}",
                    c.guards, c.name, c.want
                ));
                "failed with another message"
            }
            (false, false) => "caught",
        };
        report(&format!("{case} {outcome} in {}", took(start)));
    }

    assert!(problems.is_empty(), "{}", problems.join("\n\n"));
}

/// The cases this run injects in shard `spec`, or, when the change
/// leaves it none to inject, the line that says so.
fn this_run(spec: Option<&str>) -> Result<Vec<Case>, String> {
    let since = std::env::var("DRIFT_SINCE").ok().filter(|s| !s.is_empty());
    let files = std::env::var("DRIFT_TOUCHING").ok();
    let registry = select_since(&testkit::repo_root(), cases(), since.as_deref()).unwrap();
    if let Some(since) = since
        && registry.is_empty()
    {
        return Err(format!(
            "no drift case can be affected by the change since {since}"
        ));
    }
    let selected = touching(shard(registry, spec).unwrap(), files.as_deref());
    if files.is_some() && selected.is_empty() {
        return Err("no drift case injects a file the change touches".to_owned());
    }
    assert!(!selected.is_empty(), "shard {spec:?} holds no case");
    Ok(selected)
}

/// Writes `line` to stderr at once, past the test harness, which holds
/// what a test prints until the test ends.
#[allow(
    clippy::explicit_write,
    reason = "eprintln! goes to the test harness, which holds it until the test ends"
)]
fn report(line: &str) {
    writeln!(std::io::stderr(), "drift: {line}").unwrap();
}

/// The time since `start`, to a tenth of a second.
fn took(start: Instant) -> String {
    format!("{:.1} s", start.elapsed().as_secs_f64())
}

/// Runs `check` in `dir` with a deadline, building into `target`, and
/// returns whether it passed and its combined output.
fn run(dir: &Path, target: &Path, check: &Check) -> (bool, String) {
    let log = dir.with_extension("log");
    let out = File::create(&log).unwrap();
    let mut child = Command::new(&check.tool)
        .args(&check.args)
        .current_dir(dir)
        .env("CARGO_TARGET_DIR", target)
        // HOME stays, so rustup and cargo find their toolchains; ParleyInn's
        // own home is the copy's (ENG-14).
        .env("PARINN_HOME", dir.join(".parinn"))
        // The `[env]` of .cargo/config.toml sets this in the suite's own
        // environment; the copy's config alone decides it for the check.
        .env_remove("LIBSQLITE3_FLAGS")
        .stdin(Stdio::null())
        .stdout(out.try_clone().unwrap())
        .stderr(out)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + RUN_TIMEOUT;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if Instant::now() > deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            break None;
        }
        thread::sleep(POLL);
    };
    let output = fs::read_to_string(&log).unwrap();

    match status {
        Some(status) => (status.success(), output),
        None => (
            false,
            format!("{check} timed out after {RUN_TIMEOUT:?}\n{output}"),
        ),
    }
}

/// Sets `path`'s modification time to `time`, so cargo rebuilds what it
/// built from the file before then; a file an injection made, which the
/// copy does not hold, needs no such mark.
fn mark(path: &Path, time: SystemTime) {
    if let Ok(file) = File::options().write(true).open(path) {
        file.set_modified(time).unwrap();
    }
}

/// Replaces `work`'s contents with a copy of the checkout at `root`,
/// leaving out `.git` and `target`. Each file keeps its modification
/// time, so cargo sees an unchanged source and does not rebuild.
fn sync_copy(root: &Path, work: &Path) {
    if work.exists() {
        fs::remove_dir_all(work).unwrap();
    }
    copy_tree(root, work);
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == ".git" || name == "target" {
            continue;
        }
        let (src, dst) = (entry.path(), to.join(&name));
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&src, &dst);
            continue;
        }
        fs::copy(&src, &dst).unwrap();
        let modified = entry.metadata().unwrap().modified().unwrap();
        File::options()
            .write(true)
            .open(&dst)
            .unwrap()
            .set_modified(modified)
            .unwrap();
    }
}
