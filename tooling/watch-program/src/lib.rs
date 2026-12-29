//! The watch program: runs one check under `strace` and writes its
//! file-access report as JSON (ENG-48, ADR-2612231100). It is repository
//! tooling, no ParleyInn component: the core only reads the report. It is
//! Linux only, needs `strace` 6.8 or later to watch and Landlock ABI 2 to
//! lock, and no release ships it.
//!
//! ```sh
//! cargo run -p watch-program -- --checkout . --report /tmp/report.json -- cargo fmt --check
//! ```
//!
//! The check gets `PATH`, `HOME`, `TMPDIR`, `LANG`, `CARGO_HOME`,
//! `RUSTUP_HOME`, `CARGO_TARGET_DIR` and each variable `--env` names, and
//! nothing on stdin. `--timeout` stops it after that many seconds, an
//! hour when unset. The exit status is the check's, 124 when it outran
//! its time and 125 when `strace` did not run it to an end. A check
//! stopped for a process it left behind keeps its own status.
//!
//! The report holds `command`, `environment`, `opened` and `programs`
//! with their digests, the `names` looked up with what was found, the
//! listed `folders`, `own`, `complete`, and `not_stored`: each reason no
//! pass of the run may be stored, also named on stderr. A name holds the
//! size of a file whose digest the report does not. What the check
//! itself made or only wrote is no input of it, so `own` holds it apart:
//! the files it `opened`, the `names` it looked up, and the entries it
//! made in the `folders` it listed. Programs it built stay in `programs`,
//! with no digest. A folder it made or removed an entry in is one of the
//! `names`.
//!
//! It refuses on doubt: a run that failed, was killed or timed out, left
//! a process behind, was handed a descriptor above 2, bound, reached or
//! tried to reach an address, signalled a process it did not start, used
//! `io_uring`, read a pipe, socket or device that is not its own, ran a
//! program of `/proc`, `/sys` or `/dev`, traced itself, changed one of
//! its inputs, read another checkout or built outside this one, held a
//! variable that is not text, or made a call the program does not know.
//! A unix socket nothing has is only an absent name. A reason's detail
//! names at most the call and the address or path it used, never what
//! was sent.
//!
//! `/proc` holds links to what a process has open, runs and stands in,
//! which only the kernel can follow. A name through `/proc/self/cwd` or
//! `/proc/self/root` is reported as the one it leads to, and what is
//! opened to be read by a descriptor's own link, as `/dev/fd/3`, under its
//! real name. Such a link only looked up or written to keeps its own name.
//! Any other name that goes on past such a link is refused.
//!
//! The report holds the values of the variables the check was given, so
//! only the user who ran it can read the file.
//!
//! It runs one execution and stores nothing. Whether a test check ran no
//! test, or needed a retry, is for the program that stores passes to
//! decide and count (ENG-48).
//!
//! A GitHub runner hands its steps descriptors above 2, so a caller there
//! closes them before it starts the watch program.
//!
//! `--restrict-to REPORT` runs a restricted check instead, untraced.
//! `REPORT` is the file-access report of an earlier passing watched
//! check. A failed check's report is not refused: the caller must pass a
//! passing one. The check can read, of the machine's files, only those of
//! that report's input list, and start only its programs, through Linux
//! Landlock (ADR-2612231036). It may also read `/proc`, `/sys` and the
//! `/dev` devices that hold no file, and read and start what is in its
//! build folder and in a temporary folder of its own, given as `TMPDIR`.
//! Any other file the report holds no digest of can be neither read nor
//! started, because its contents are no fact of the input list. The build
//! folder is `CARGO_TARGET_DIR`, or `target` in the checkout, and is made
//! when absent; one that is or holds the checkout is not opened to the
//! check. Every right is required: where the kernel does not take
//! the whole lock the check does not run, and no check runs on a report
//! that is missing, unreadable or not `complete`. Nor does one run where
//! `/proc` shows another PID namespace's ids, which would hide a process
//! left behind. The report of a restricted check holds `command`,
//! `environment`, `complete` and `not_stored`, and no file. No pass of
//! such a check is stored when it failed, was killed or timed out, was
//! handed a descriptor above 2, left a process of its group behind (one
//! that left the group is not seen), when a file of the input list
//! changed while it ran, or when the build folder held a build. A command
//! whose own program the input list does not name ends with 126; one the
//! check starts later only fails to start. The lock refuses no name
//! looked up, folder listed or file only `stat`-ed, which are compared
//! apart from it, and no file only written, which is no input.
//!
//! `earlier-build`: the run opened or started a file that it did not make
//! and that lies under `CARGO_TARGET_DIR`, or under a folder of the
//! checkout holding `CACHEDIR.TAG`. Cargo reuses what it built before
//! without reading the sources again, so only a run with an empty build
//! folder can be stored.
//!
//! `other-checkout`: the run read, listed or wrote outside the checkout
//! in another checkout or in a build folder, whatever named it: a folder
//! holding `CACHEDIR.TAG`, `.rustc_info.json` or `.cargo-lock`. The
//! registry and git caches of `CARGO_HOME` and all of `RUSTUP_HOME` are
//! no build folders.

mod descriptors;
mod inspect;
mod lock;
mod observe;
mod options;
mod program;
pub mod report;
mod reported;
mod restricted;
mod run;
mod system;
mod trace;

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use observe::{Accesses, absolute};
use options::Options;
use report::{FileAccessReport, Reason, RestrictedCheckReport};
use run::Ended;
use trace::{Event, Parser};

/// The variables a check gets without being asked for.
const BASE: &[&str] = &[
    "PATH",
    "HOME",
    "TMPDIR",
    "LANG",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "CARGO_TARGET_DIR",
];

/// The exit status when the check outran its time.
const TIMED_OUT: u8 = 124;

/// The exit status when `strace` did not run the check to an end.
const NOT_RUN: u8 = 125;

#[derive(Debug)]
pub enum Error {
    Usage(options::UsageError),
    NotFound(String),
    Io(&'static str, io::Error),
    /// `strace` ended without running the check.
    NotWatched,
    /// The restricted check was not started.
    Restrict(lock::RestrictError),
}

impl Error {
    /// The exit status the program ends with on this error.
    pub fn status(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::NotFound(_) => 127,
            Self::Io(..) | Self::NotWatched | Self::Restrict(_) => NOT_RUN,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(what) => write!(f, "{what}\n{}", options::USAGE),
            Self::NotFound(command) => write!(f, "command not found: {command}"),
            Self::Io(what, _) => write!(f, "cannot {what}"),
            Self::NotWatched => write!(f, "strace did not run the check"),
            Self::Restrict(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Usage(error) => error.source(),
            Self::Io(_, source) => Some(source),
            Self::Restrict(error) => error.source(),
            _ => None,
        }
    }
}

fn io_error(what: &'static str) -> impl Fn(io::Error) -> Error {
    move |e| Error::Io(what, e)
}

/// The variables the check is given, from `var`. A value that is not
/// text is left out and refused.
fn environment(
    asked: &[String],
    var: impl Fn(&str) -> Option<OsString>,
    report: &mut FileAccessReport,
) {
    let names = BASE.iter().copied().chain(asked.iter().map(String::as_str));
    for name in names {
        let value = var(name).and_then(|value| {
            value
                .into_string()
                .map_err(|_| report.refuse(Reason::EnvironmentUnreadable, name))
                .ok()
        });
        report.environment.insert(name.to_owned(), value);
    }
}

/// The program `command` names, searched as the shell would, and the
/// names tried before it.
fn find(command: &str, path: &str, start: &str) -> Result<(String, Vec<String>), Error> {
    if command.contains('/') {
        return Ok((absolute(start, command), Vec::new()));
    }
    let mut missed = Vec::new();
    for folder in path.split(':') {
        let tried = absolute(&absolute(start, folder), command);
        let runs =
            fs::metadata(&tried).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
        if runs {
            return Ok((tried, missed));
        }
        missed.push(tried);
    }
    Err(Error::NotFound(command.to_owned()))
}

/// The events of the trace at `path`. The last line of a run that was
/// stopped may be cut short, and is left out.
fn events(path: &Path, stopped: bool, report: &mut FileAccessReport) -> io::Result<Vec<Event>> {
    let mut parser = Parser::default();
    let mut events = Vec::new();
    let mut lines = BufReader::new(fs::File::open(path)?).lines().peekable();
    while let Some(line) = lines.next() {
        match parser.line(&line?) {
            Ok(event) => events.extend(event),
            Err(_) if stopped && lines.peek().is_none() => {}
            Err(why) => report.refuse(Reason::TraceUnreadable, why),
        }
    }
    Ok(events)
}

/// How the check's first process ended, as a status: 128 and more for a
/// signal.
fn outcome(events: &[Event], report: &mut FileAccessReport) -> Option<u8> {
    let root = events.first().map(|event| match event {
        Event::Call(call) => call.pid,
        Event::Exited { pid, .. } | Event::Killed { pid, .. } => *pid,
    })?;
    events.iter().find_map(|event| match event {
        Event::Exited { pid, status } if *pid == root => {
            if *status != 0 {
                report.refuse(Reason::Failed, format!("exit status {status}"));
            }
            u8::try_from(*status).ok()
        }
        Event::Killed { pid, signal } if *pid == root => {
            report.refuse(Reason::Killed, signal.as_str());
            Some(128)
        }
        _ => None,
    })
}

/// A folder of this run's own for the trace and the start marker.
struct Scratch(PathBuf);

impl Scratch {
    /// Makes one under a name nothing holds yet. Another run may have the
    /// same process id, because each PID namespace counts its own, and a
    /// killed one leaves its folder behind.
    fn new(temp: &Path) -> io::Result<Self> {
        let mut number: u64 = 0;
        loop {
            let path = temp.join(format!("watch-program-{}-{number}", std::process::id()));
            // The trace holds what the check sent and read.
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => number += 1,
                Err(e) => return Err(e),
            }
        }
    }

    /// Removes the folder, so that a failure to is told.
    fn close(&self) -> io::Result<()> {
        fs::remove_dir_all(&self.0)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Only after an earlier error, which is the one to tell, or
        // after `close`, when there is nothing left.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What the watch program asks of the machine it runs on.
struct Host<'a, V, R> {
    /// The value of an environment variable.
    var: V,
    /// Runs the `strace` command until it ends or is stopped.
    run: R,
    /// This process's folder under `/proc`.
    process: &'a Path,
}

/// What a run of either kind knows before the check starts.
struct Prepared {
    checkout: String,
    report: FileAccessReport,
    /// The program's path.
    program: String,
    /// The names searched for it that nothing had.
    missed: Vec<String>,
}

/// Settles the check's environment and program, and refuses what is
/// already wrong before it starts.
fn prepare<V, R>(options: &Options, start: &str, host: &Host<'_, V, R>) -> Result<Prepared, Error>
where
    V: Fn(&str) -> Option<OsString>,
{
    let checkout = fs::canonicalize(&options.checkout).map_err(io_error("open the checkout"))?;
    let checkout = checkout.display().to_string();
    let mut report = FileAccessReport {
        command: options.command.clone(),
        ..FileAccessReport::default()
    };
    environment(&options.env, &host.var, &mut report);
    let value = |name: &str| report.environment.get(name).cloned().flatten();
    let path = value("PATH").unwrap_or_default();
    let (program, missed) = find(&options.command[0], &path, start)?;
    if let Some(folder) = value("CARGO_TARGET_DIR")
        && !Path::new(&inspect::resolve(&absolute(start, &folder)).path).starts_with(&checkout)
    {
        report.refuse(Reason::OtherCheckout, format!("build folder {folder}"));
    }
    for descriptor in
        descriptors::inherited(host.process).map_err(io_error("list the open descriptors"))?
    {
        report.refuse(Reason::HandedOpenFile, format!("descriptor {descriptor}"));
    }
    Ok(Prepared {
        checkout,
        report,
        program,
        missed,
    })
}

/// The caller's folder for temporary files.
fn temporary<V>(var: &V) -> PathBuf
where
    V: Fn(&str) -> Option<OsString>,
{
    var("TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from)
}

/// The check's status as this program passes it on: its own, or 128
/// and more for a signal.
fn passed_on(status: std::process::ExitStatus) -> u8 {
    status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .or_else(|| u8::try_from(128 + status.signal()?).ok())
        .unwrap_or(u8::MAX)
}

/// Runs the check `options` names and builds its report and status.
fn watch<V, R>(
    options: &Options,
    start: &str,
    host: &Host<'_, V, R>,
) -> Result<(FileAccessReport, u8), Error>
where
    V: Fn(&str) -> Option<OsString>,
    R: Fn(Command, &Path, Duration) -> io::Result<Ended>,
{
    let Prepared {
        checkout,
        mut report,
        program,
        missed,
    } = prepare(options, start, host)?;

    let temp = temporary(&host.var);
    let scratch = Scratch::new(&temp).map_err(io_error("make a temporary folder"))?;
    let marker = scratch.0.join("start");
    fs::write(&marker, "").map_err(io_error("mark the start"))?;
    let since = inspect::stamp(&marker).map_err(io_error("mark the start"))?;
    // File systems stamp changes in ticks: a change the check makes
    // must land in a later one than the marker's.
    std::thread::sleep(Duration::from_millis(20));

    let mut check = options.command.clone();
    check[0].clone_from(&program);
    let trace = scratch.0.join("trace");
    let mut command = run::strace(&check, &report.environment, &trace);
    command.current_dir(start);
    let ended = (host.run)(command, &trace, options.timeout)
        .map_err(io_error("run the check under strace"))?;
    let events =
        events(&trace, ended.stopped.is_some(), &mut report).map_err(io_error("read the trace"))?;
    if events.is_empty() {
        return Err(Error::NotWatched);
    }
    let finished = outcome(&events, &mut report);
    if let Some(reason) = ended.stopped {
        // The arguments may hold a secret; the report has them.
        report.refuse(reason, options.command[0].as_str());
    }
    let mut accesses = Accesses::of(&events, start);
    for name in missed {
        accesses.names.entry(name).or_insert(Some(false));
    }
    inspect::inspect(&mut report, accesses, &checkout, start, since);
    report.finish();
    scratch
        .close()
        .map_err(io_error("remove the temporary folder"))?;
    let status = ended.status;
    let status = match ended.stopped {
        Some(Reason::TimedOut) => TIMED_OUT,
        Some(_) => finished.unwrap_or(NOT_RUN),
        None => passed_on(status),
    };
    Ok((report, status))
}

/// Writes `bytes` to `path`, readable by this user alone: the report
/// holds the values of the variables the check was given.
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(bytes)
}

/// Runs the watch program with `args`, from the folder `start`: watches
/// the check, writes the report, names each reason no pass may be
/// stored on `terminal`, and returns the check's exit status. `process`
/// is this process's folder under `/proc`, whose descriptors the check
/// would be handed.
pub fn main_with(
    args: impl IntoIterator<Item = String>,
    start: &Path,
    var: impl Fn(&str) -> Option<OsString>,
    process: &Path,
    terminal: &mut impl Write,
) -> Result<u8, Error> {
    let host = Host {
        var,
        run: run::supervise,
        process,
    };
    main_on(args, start, &host, terminal)
}

fn main_on<V, R>(
    args: impl IntoIterator<Item = String>,
    start: &Path,
    host: &Host<'_, V, R>,
    terminal: &mut impl Write,
) -> Result<u8, Error>
where
    V: Fn(&str) -> Option<OsString>,
    R: Fn(Command, &Path, Duration) -> io::Result<Ended>,
{
    let options = Options::parse(args).map_err(Error::Usage)?;
    let start = start.display().to_string();
    let (report, status, json) = if let Some(report) = &options.restrict_to {
        let (report, status) = restricted::run(&options, report, &start, host)?;
        let json = serde_json::to_vec(&RestrictedCheckReport::of(&report));
        (report, status, json)
    } else {
        let (report, status) = watch(&options, &start, host)?;
        let json = serde_json::to_vec(&report);
        (report, status, json)
    };
    let json = json.map_err(|e| Error::Io("write the report", e.into()))?;
    write_private(&options.report, &json).map_err(io_error("write the report"))?;
    for not_stored in &report.not_stored {
        let (name, detail) = (not_stored.reason.name(), &not_stored.detail);
        writeln!(terminal, "watch-program: pass not stored, {name}: {detail}")
            .map_err(io_error("write to the terminal"))?;
    }
    Ok(status)
}

#[cfg(test)]
mod tests;
