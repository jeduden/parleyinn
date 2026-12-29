//! Timing one sample of a benchmark. Each blocking wait has a deadline
//! (ENG-03): a program that does not exit within it is an error, not a
//! slow sample, so a hung benchmark fails the run instead of stalling
//! the CI job until its timeout.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::fixture;
use crate::suite::{Benchmark, Fixture, HOOK_LINES};

mod restore_block;

/// How long one sample may take before it is an error.
pub const DEADLINE: Duration = Duration::from_secs(10);

/// How long preparing a sample's fixture may take.
pub const PREPARE_DEADLINE: Duration = Duration::from_secs(120);

/// Times `program` started with `args` until it exits, its standard
/// streams discarded. The time is taken on the thread that waits, so it
/// counts the program's start and run and nothing of the wait for the
/// result.
///
/// # Errors
///
/// Fails when the program cannot start, exits unsuccessfully, or has
/// not exited by `deadline`; it is then left to finish on its own.
pub fn time_program(program: &Path, args: &[&str], deadline: Duration) -> Result<Duration, String> {
    time_program_in(program, args, &[], deadline)
}

/// A generated clone and the planned command of its check, as a core
/// plans it: made once, outside every sample's time, and shared by the
/// samples of a planned check's benchmarks.
#[derive(Debug)]
pub struct Planned {
    pub worktree: fixture::Worktree,
    pub command: String,
}

/// What the samples of a run share, made the first time a benchmark
/// needs it and removed when dropped: each generated clone, by the core
/// that planned its check and its size, each home holding pins, by the
/// core that took them and its counts of pins and quarantines, each home
/// whose run joined rooms, by the core and its counts of rooms and pins,
/// and each home holding runs, by the core that recorded them, how many and their
/// lines.
#[derive(Debug, Default)]
pub struct Shared {
    planned: RefCell<BTreeMap<(PathBuf, usize, u64), Rc<Planned>>>,
    prepared: RefCell<BTreeMap<(PathBuf, usize, usize), Rc<restore_block::Prepared>>>,
    joined: RefCell<BTreeMap<(PathBuf, usize, usize), Rc<restore_block::Prepared>>>,
    recorded: RefCell<BTreeMap<(PathBuf, usize, usize), Rc<fixture::Home>>>,
}

impl Shared {
    /// The clone of `files` files and `bytes` bytes `program` planned
    /// its check over, made now if no sample made it yet.
    ///
    /// # Errors
    ///
    /// Fails when the worktree cannot be written, `git` cannot commit
    /// it, or the core gives no planned command.
    pub fn planned(&self, program: &Path, files: usize, bytes: u64) -> Result<Rc<Planned>, String> {
        let key = (program.to_path_buf(), files, bytes);
        if let Some(made) = self.planned.borrow().get(&key) {
            return Ok(Rc::clone(made));
        }
        let made = Rc::new(plan_clone(program, files, bytes)?);
        self.planned.borrow_mut().insert(key, Rc::clone(&made));

        Ok(made)
    }

    /// The home `program` prepared with `pins` pins and `quarantines`
    /// quarantines, made now if no sample made it yet.
    fn prepared(
        &self,
        program: &Path,
        pins: usize,
        quarantines: usize,
    ) -> Result<Rc<restore_block::Prepared>, String> {
        let key = (program.to_path_buf(), pins, quarantines);
        if let Some(made) = self.prepared.borrow().get(&key) {
            return Ok(Rc::clone(made));
        }
        let made = Rc::new(restore_block::prepare(program, pins, quarantines)?);
        self.prepared.borrow_mut().insert(key, Rc::clone(&made));

        Ok(made)
    }

    /// The home `program` prepared with a run joined to `rooms` rooms that
    /// hold `pins` pins, made now if no sample made it yet.
    fn joined(
        &self,
        program: &Path,
        rooms: usize,
        pins: usize,
    ) -> Result<Rc<restore_block::Prepared>, String> {
        let key = (program.to_path_buf(), rooms, pins);
        if let Some(made) = self.joined.borrow().get(&key) {
            return Ok(Rc::clone(made));
        }
        let made = retried(ATTEMPTS, settle, || {
            restore_block::joined_rooms::prepare(program, rooms, pins)
        })?;
        let made = Rc::new(made);
        self.joined.borrow_mut().insert(key, Rc::clone(&made));

        Ok(made)
    }

    /// The home `program` recorded `runs` runs of `lines` lines in, made
    /// now if no sample made it yet.
    fn recorded(
        &self,
        program: &Path,
        runs: usize,
        lines: usize,
    ) -> Result<Rc<fixture::Home>, String> {
        let key = (program.to_path_buf(), runs, lines);
        if let Some(made) = self.recorded.borrow().get(&key) {
            return Ok(Rc::clone(made));
        }
        let home = fixture::Home::with_runs(&std::env::temp_dir(), runs, lines)
            .map_err(|e| format!("make a home: {e}"))?;
        time_program_in(program, &["ingest", "--all"], &home.env(), PREPARE_DEADLINE)?;
        let made = Rc::new(home);
        self.recorded.borrow_mut().insert(key, Rc::clone(&made));

        Ok(made)
    }
}

/// The settings every `git` the fixture starts takes on its command
/// line, so no configuration of the machine's changes the clone and no
/// maintenance of git's writes while a sample reads it.
const GIT_SETTINGS: [&str; 14] = [
    "-c",
    "user.name=benchmark",
    "-c",
    "user.email=benchmark@example.com",
    "-c",
    "commit.gpgsign=false",
    "-c",
    "init.defaultBranch=main",
    "-c",
    "gc.auto=0",
    "-c",
    "maintenance.auto=false",
    "-c",
    "core.autocrlf=false",
];

/// Generates a worktree of `files` files and `bytes` bytes, commits it
/// with `git`, and has `program` plan its check.
fn plan_clone(program: &Path, files: usize, bytes: u64) -> Result<Planned, String> {
    let worktree = fixture::Worktree::generate(&std::env::temp_dir(), files, bytes)
        .map_err(|e| format!("generate a worktree: {e}"))?;
    let root = worktree.root().to_path_buf();
    let top = root.to_string_lossy().into_owned();
    // `git` reads no configuration of the machine's: its home is the
    // clone's own directory, which holds none. Nor does the core read
    // the machine's ParleyInn home (ENG-14): its home is in the clone's
    // git directory, outside the worktree a match reads.
    let env = [
        ("HOME", root.clone()),
        ("PARINN_HOME", root.join(".git/parinn-home")),
        ("GIT_CONFIG_NOSYSTEM", PathBuf::from("1")),
    ];
    for step in [
        &["init", "-q"][..],
        &["add", "-A"],
        &["commit", "-q", "-m", "generated"],
    ] {
        let args: Vec<&str> = ["-C", top.as_str()]
            .into_iter()
            .chain(GIT_SETTINGS)
            .chain(step.iter().copied())
            .collect();
        time_program_in(Path::new("git"), &args, &env, PREPARE_DEADLINE)?;
    }
    let checks = root.join(fixture::CHECKS).to_string_lossy().into_owned();
    let args = [
        "result-receipt",
        "plan",
        "--checks",
        checks.as_str(),
        "--script",
        "scripts/check.sh",
        "--program",
        "scripts/gate.sh",
    ];
    let plan = output_of(program, &args, &env, PREPARE_DEADLINE)?;
    let command = fixture::planned_command(&plan, &checks)
        .ok_or_else(|| format!("{} result-receipt plan gave no command", program.display()))?;

    Ok(Planned { worktree, command })
}

/// What `program` started with `args` and `env` printed, by `deadline`.
///
/// # Errors
///
/// As [`time_program_answering`].
pub fn output_of(
    program: &Path,
    args: &[&str],
    env: &[(&str, PathBuf)],
    deadline: Duration,
) -> Result<String, String> {
    time_program_answering(program, args, env, Vec::new(), deadline).map(|(_, printed)| printed)
}

/// Times one sample of `benchmark` against the core executable
/// `program`: over a fresh fixture, made before and removed after, that
/// counts nothing of the time, but for what the samples of a run
/// `shared`.
///
/// # Errors
///
/// Fails when the fixture cannot be made, or as [`time_program`].
pub fn time_benchmark(
    program: &Path,
    benchmark: &Benchmark,
    deadline: Duration,
    shared: &Shared,
) -> Result<Duration, String> {
    match benchmark.fixture {
        Fixture::None => time_program(program, benchmark.args, deadline),
        Fixture::Transcript { lines } => {
            let home =
                fixture::Home::with_transcript(&std::env::temp_dir(), &fixture::transcript(lines))
                    .map_err(|e| format!("make the fixture of {}: {e}", benchmark.name))?;
            time_program_in(program, benchmark.args, &home.env(), deadline)
        }
        Fixture::Search { lines, prepare } => {
            let home =
                fixture::Home::with_transcript(&std::env::temp_dir(), &fixture::transcript(lines))
                    .map_err(|e| format!("make the fixture of {}: {e}", benchmark.name))?;
            time_program_in(program, prepare, &home.env(), PREPARE_DEADLINE)
                .map_err(|e| format!("prepare the fixture of {}: {e}", benchmark.name))?;
            let input = fixture::SEARCH_REQUESTS.as_bytes().to_vec();
            time_program_fed(program, benchmark.args, &home.env(), input, deadline)
        }
        Fixture::Runs { runs, lines } => {
            let home = fixture::Home::with_runs(&std::env::temp_dir(), runs, lines)
                .map_err(|e| format!("make the fixture of {}: {e}", benchmark.name))?;
            time_program_in(program, benchmark.args, &home.env(), deadline)
        }
        Fixture::HookInput { hook } => retried(ATTEMPTS, settle, || {
            hook_sample(program, benchmark, hook, None, deadline)
        }),
        Fixture::RecordedRuns { hook, runs, lines } => {
            let recorded = shared
                .recorded(program, runs, lines)
                .map_err(|e| format!("prepare the fixture of {}: {e}", benchmark.name))?;
            retried(ATTEMPTS, settle, || {
                hook_sample(program, benchmark, hook, Some(&recorded), deadline)
            })
        }
        Fixture::RestoreBlock { pins, quarantines } => {
            let prepared = shared
                .prepared(program, pins, quarantines)
                .map_err(|e| format!("prepare the fixture of {}: {e}", benchmark.name))?;
            retried(ATTEMPTS, settle, || {
                restore_block::sample(program, benchmark, &prepared, pins, deadline)
            })
        }
        Fixture::JoinedRooms { rooms, pins } => {
            let prepared = shared
                .joined(program, rooms, pins)
                .map_err(|e| format!("prepare the fixture of {}: {e}", benchmark.name))?;
            retried(ATTEMPTS, settle, || {
                restore_block::sample(program, benchmark, &prepared, pins, deadline)
            })
        }
        Fixture::PlannedCheck { hook, files, bytes } => {
            let planned = shared.planned(program, files, bytes)?;
            retried(ATTEMPTS, settle, || {
                planned_sample(program, benchmark, hook, &planned, deadline)
            })
        }
    }
}

/// How one attempt at a sample ended when it did not give a time.
#[derive(Debug, PartialEq, Eq)]
enum Attempt {
    /// The hook handler counted that it overran its hook budget.
    Overran(String),
    /// The sample could not be taken at all.
    Failed(String),
}

/// How many times a hook sample is taken before its overruns are the
/// handler's.
const ATTEMPTS: usize = 6;

/// How long the benchmark waits after a sample's first overrun before
/// it takes the sample again; each further wait is twice the one before,
/// so the attempts together outlast a stall of several seconds.
const SETTLE: Duration = Duration::from_millis(300);

/// How long the benchmark lets a flush of the disk take before it samples
/// anyway.
const FLUSH_DEADLINE: Duration = Duration::from_secs(5);

/// The wait after a sample's `overruns`-th overrun, counted from one.
fn pause(overruns: usize) -> Duration {
    let doublings = u32::try_from(overruns.saturating_sub(1)).unwrap_or(u32::MAX);
    SETTLE.saturating_mul(2_u32.saturating_pow(doublings))
}

/// Waits `pause` for the disk to calm down.
fn settle(pause: Duration) {
    thread::sleep(pause);
}

/// What `attempt` gives, a sample's time or a prepared home, taken again
/// after `settle` of the next [`pause`] while its handler overran its hook
/// budget, up to `attempts` times. The handler commits durably (NFR-02), and a disk that stalls its `fsync` past the
/// budget under one sample passes on a fresh home a moment later; a
/// handler that overruns every time fails the benchmark. Any other
/// failure is final.
fn retried<T>(
    attempts: usize,
    mut settle: impl FnMut(Duration),
    mut attempt: impl FnMut() -> Result<T, Attempt>,
) -> Result<T, String> {
    let mut taken = 1;
    loop {
        match attempt() {
            Ok(given) => return Ok(given),
            Err(Attempt::Failed(e)) => return Err(e),
            Err(Attempt::Overran(e)) if taken >= attempts => return Err(e),
            Err(Attempt::Overran(_)) => {
                settle(pause(taken));
                taken += 1;
            }
        }
    }
}

/// One sample of a hook handler over a fresh home, holding a copy of
/// the ParleyInn home of `recorded` if given, failed as
/// [`Attempt::Overran`] when its handler counted an overrun.
fn hook_sample(
    program: &Path,
    benchmark: &Benchmark,
    hook: &str,
    recorded: Option<&fixture::Home>,
    deadline: Duration,
) -> Result<Duration, Attempt> {
    let home =
        fixture::Home::with_transcript(&std::env::temp_dir(), &fixture::transcript(HOOK_LINES))
            .and_then(|home| {
                recorded.map_or(Ok(()), |from| home.copy_parinn_home(from))?;
                Ok(home)
            })
            .map_err(|e| Attempt::Failed(format!("make the fixture of {}: {e}", benchmark.name)))?;
    // Flush what earlier work left dirty, so the handler's own durable
    // commit does not wait on it. A flush that fails or times out only
    // costs a retry, and the host may have no `sync` at all.
    let _ = time_program(Path::new("sync"), &[], FLUSH_DEADLINE);
    let input = home.hook_input(hook).into_bytes();
    let took = time_program_fed(program, benchmark.args, &home.env(), input, deadline)
        .map_err(Attempt::Failed)?;
    unexceeded(&home, benchmark.name).map(|()| took)
}

/// What a harness's stand-in runs to bind the run to its worktree: the
/// core's `SessionStart` hook handler on the hook input at `$2`, then
/// its MCP server, which takes that session binding as it starts. The
/// last command is the shell's own, so the shell stays the server's
/// parent rather than becoming the server.
const BIND: &str = r#""$1" hook SessionStart < "$2" && "$1" mcp < /dev/null; s=$?; exit "$s""#;

/// One sample of a planned check's tool call on `hook` over a fresh
/// home whose run's worktree is `planned`'s clone, bound as a harness
/// session's would be, outside the time. Failed as [`Attempt::Overran`]
/// when its handler counted an overrun or left the match unknown.
fn planned_sample(
    program: &Path,
    benchmark: &Benchmark,
    hook: &str,
    planned: &Planned,
    deadline: Duration,
) -> Result<Duration, Attempt> {
    let name = benchmark.name;
    let failed = |e: String| Attempt::Failed(format!("{name}: {e}"));
    let home =
        fixture::Home::with_transcript(&std::env::temp_dir(), &fixture::transcript(HOOK_LINES))
            .map_err(|e| failed(format!("make the fixture: {e}")))?;
    bind(program, &home, planned.worktree.root()).map_err(failed)?;
    let _ = time_program(Path::new("sync"), &[], FLUSH_DEADLINE);
    let input = home.tool_call_input(hook, &planned.command).into_bytes();
    let took = time_program_fed(program, benchmark.args, &home.env(), input, deadline)
        .map_err(Attempt::Failed)?;
    unexceeded(&home, name)?;
    matched(&home, name).map(|()| took)
}

/// Binds `home`'s harness session to the worktree at `worktree`: its
/// `SessionStart` hook observation, taken by its MCP server under a
/// harness process's stand-in.
#[cfg(unix)]
fn bind(program: &Path, home: &fixture::Home, worktree: &Path) -> Result<(), String> {
    let start = home
        .write("start.json", &home.session_start_in(worktree))
        .map_err(|e| format!("write the hook input: {e}"))?;
    let harness = home
        .harness()
        .map_err(|e| format!("make the harness's stand-in: {e}"))?;
    let core = program.to_string_lossy();
    let start = start.to_string_lossy();
    let args = ["-c", BIND, "claude", &core, &start];
    time_program_in(&harness, &args, &home.env(), PREPARE_DEADLINE)
        .map(drop)
        .map_err(|e| format!("bind the run to its worktree: {e}"))
}

/// Off Unix there is no shell to stand in for a harness process.
#[cfg(not(unix))]
fn bind(_: &Path, _: &fixture::Home, _: &Path) -> Result<(), String> {
    Err("a planned check's benchmark binds its run under a Unix shell".to_owned())
}

/// Fails when the hook handler that ran over `home` left its worktree
/// match unknown: no session binding was taken, the match met something
/// it does not follow, or its read ran past the hook budget. Off Linux
/// no process ancestry is read, so no binding is taken and the match is
/// always unknown: there the sample times that.
fn matched(home: &fixture::Home, name: &str) -> Result<(), Attempt> {
    const COUNTER: &str = "worktree_match_unknown";
    let counted = home
        .counted(COUNTER)
        .map_err(|e| Attempt::Failed(format!("{name}: read the audit log: {e}")))?;
    if counted && cfg!(target_os = "linux") {
        return Err(Attempt::Overran(format!(
            "{name}: the handler counted {COUNTER}: no worktree match was timed"
        )));
    }

    Ok(())
}

/// Fails when the hook handler that ran over `home` counted that it
/// overran its hook budget (NFR-02): the benchmark times the unconfined
/// release core, where the absolute budget is meaningful.
fn unexceeded(home: &fixture::Home, name: &str) -> Result<(), Attempt> {
    const COUNTER: &str = "hook_budget_exceeded";
    let counted = home
        .counted(COUNTER)
        .map_err(|e| Attempt::Failed(format!("{name}: read the audit log: {e}")))?;
    if counted {
        return Err(Attempt::Overran(format!(
            "{name}: the handler counted {COUNTER}: it overran its hook budget"
        )));
    }

    Ok(())
}

/// Times `program` as [`time_program_in`] does, with `input` on its
/// stdin, which is then closed, as a harness hands a hook handler its
/// hook input.
///
/// # Errors
///
/// As [`time_program`].
pub fn time_program_fed(
    program: &Path,
    args: &[&str],
    env: &[(&str, std::path::PathBuf)],
    input: Vec<u8>,
    deadline: Duration,
) -> Result<Duration, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .envs(env.iter().map(|(k, v)| (*k, v.as_os_str())))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    waited(program, args, deadline, move || {
        let started = Instant::now();
        let status = command.spawn().and_then(|mut child| {
            if let Some(mut stdin) = child.stdin.take() {
                // A program that exits without reading its input is
                // timed all the same.
                let _ = stdin.write_all(&input);
            }
            child.wait()
        });
        (started.elapsed(), status)
    })
}

/// Times `program` as [`time_program_fed`] does, its stdout read until
/// it closes: the time and what it printed.
///
/// # Errors
///
/// As [`time_program`]; an unsuccessful exit's error ends with the last
/// line the program printed.
pub fn time_program_answering(
    program: &Path,
    args: &[&str],
    env: &[(&str, PathBuf)],
    input: Vec<u8>,
    deadline: Duration,
) -> Result<(Duration, String), String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .envs(env.iter().map(|(k, v)| (*k, v.as_os_str())))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let (printed, read) = mpsc::channel();
    let took = waited(program, args, deadline, move || {
        let started = Instant::now();
        let status = command.spawn().and_then(|mut child| {
            // As in [`time_program_fed`]; the pipe closes as it drops.
            let _ = child.stdin.take().map(|mut stdin| stdin.write_all(&input));
            let mut out = String::new();
            let piped = child.stdout.take();
            piped.map_or(Ok(0), |mut s| s.read_to_string(&mut out))?;
            let _ = printed.send(out);
            child.wait()
        });
        (started.elapsed(), status)
    });
    let printed = read.try_recv().unwrap_or_default();

    match (took, last_line(&printed)) {
        (Ok(took), _) => Ok((took, printed)),
        (Err(e), Some(line)) => Err(format!("{e}: {line}")),
        (Err(e), None) => Err(e),
    }
}

/// The last line of `printed` that is not blank, trimmed.
fn last_line(printed: &str) -> Option<&str> {
    printed.lines().map(str::trim).rfind(|l| !l.is_empty())
}

/// The time `run`, on a thread of its own, says its program took, by
/// `deadline`: an error when it fails to start, exits unsuccessfully or
/// has not exited by then.
fn waited(
    program: &Path,
    args: &[&str],
    deadline: Duration,
    run: impl FnOnce() -> (Duration, std::io::Result<std::process::ExitStatus>) + Send + 'static,
) -> Result<Duration, String> {
    let (done, result) = mpsc::channel();
    thread::spawn(move || {
        let _ = done.send(run());
    });

    let shown = program.display();
    match result.recv_timeout(deadline) {
        Ok((took, Ok(status))) if status.success() => Ok(took),
        Ok((_, Ok(status))) => Err(format!("{shown} {} exited {status}", args.join(" "))),
        Ok((_, Err(err))) => Err(format!("start {shown}: {err}")),
        Err(_) => Err(format!(
            "{shown} {} did not exit within {deadline:?}",
            args.join(" ")
        )),
    }
}

/// Times `program` as [`time_program`] does, with `env` set beside the
/// environment it inherits.
///
/// # Errors
///
/// As [`time_program`].
pub fn time_program_in(
    program: &Path,
    args: &[&str],
    env: &[(&str, std::path::PathBuf)],
    deadline: Duration,
) -> Result<Duration, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .envs(env.iter().map(|(k, v)| (*k, v.as_os_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    waited(program, args, deadline, move || {
        let started = Instant::now();
        let status = command.status();
        (started.elapsed(), status)
    })
}

/// Takes `count` samples of `benchmark` with `time`, after one warm-up
/// sample it discards, so the first sample does not pay for a cold
/// page cache the others do not.
///
/// # Errors
///
/// Fails on the first sample `time` cannot take, naming the benchmark.
pub fn sample(
    benchmark: &Benchmark,
    count: usize,
    time: &mut dyn FnMut(&Benchmark) -> Result<Duration, String>,
) -> Result<Vec<u64>, String> {
    let name = benchmark.name;
    time(benchmark).map_err(|e| format!("{name}: {e}"))?;
    (0..count)
        .map(|_| {
            time(benchmark)
                .map(|took| u64::try_from(took.as_nanos()).unwrap_or(u64::MAX))
                .map_err(|e| format!("{name}: {e}"))
        })
        .collect()
}

#[cfg(test)]
mod tests;
