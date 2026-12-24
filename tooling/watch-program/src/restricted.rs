//! A restricted check (ENG-48): the check, run able to read and start
//! only the files an earlier watched run's report holds a digest of, and
//! not traced.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::inspect::{self, Stamp};
use crate::lock::{self, Allowed, RestrictError};
use crate::observe::absolute;
use crate::options::Options;
use crate::report::{FileAccessReport, Reason};
use crate::reported;
use crate::run::{self, Ended};
use crate::{Error, Host, Prepared, Scratch, TIMED_OUT, io_error, passed_on, prepare, temporary};

/// What opens the tag cargo leaves in a build folder it made.
const TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n";

/// The exit status when the lock kept the check's program from starting.
const NOT_STARTED: u8 = 126;

/// Runs the check `options` names as a restricted check of the input
/// list of the file-access report at `from`. It never runs it
/// unrestricted.
pub fn run<V, R>(
    options: &Options,
    from: &Path,
    start: &str,
    host: &Host<'_, V, R>,
) -> Result<(FileAccessReport, u8), Error>
where
    V: Fn(&str) -> Option<OsString>,
{
    // Otherwise a process left behind would go unseen.
    run::require_own_ids(Path::new("/proc")).map_err(io_error("see the check's processes"))?;
    let files = reported::read(from).map_err(io_error("read the file-access report"))?;
    let Prepared {
        checkout,
        mut report,
        program,
        ..
    } = prepare(options, start, host)?;

    let scratch =
        Scratch::new(&temporary(&host.var)).map_err(io_error("make a temporary folder"))?;
    let own = scratch.0.join("tmp");
    fs::create_dir(&own).map_err(io_error("make a temporary folder"))?;
    let build =
        build_folder(&mut report, &checkout, start).map_err(io_error("make the build folder"))?;
    let allowed = Allowed::of(&files, build.into_iter().chain([own.clone()]));
    let since = mark(&scratch.0).map_err(io_error("mark the start"))?;

    let mut command = command(options, &report, &program, &own);
    command.current_dir(start);
    let status = match lock::spawn(&allowed, &mut command) {
        Ok(child) => {
            let ended = run::supervise_group(child, options.timeout)
                .map_err(io_error("wait for the check"))?;
            judge(&mut report, &ended, &options.command[0])
        }
        // A program the input list does not name is a check that fails.
        Err(RestrictError::NotStarted(e)) if e.kind() == io::ErrorKind::PermissionDenied => {
            report.refuse(Reason::Failed, format!("cannot start: {e}"));
            NOT_STARTED
        }
        Err(e) => return Err(Error::Restrict(e)),
    };
    changed(&mut report, &allowed, since);
    report.finish();
    scratch
        .close()
        .map_err(io_error("remove the temporary folder"))?;
    Ok((report, status))
}

/// The check's command, with the environment a watched run gives it
/// but for a temporary folder of its own.
fn command(
    options: &Options,
    report: &FileAccessReport,
    program: &str,
    temporary: &Path,
) -> Command {
    let mut command = Command::new(program);
    let environment = &report.environment;
    command
        .args(&options.command[1..])
        .env_clear()
        .envs(
            environment
                .iter()
                .filter_map(|(k, v)| Some((k, v.as_ref()?))),
        )
        .env("TMPDIR", temporary)
        .stdin(Stdio::null())
        .process_group(0);
    command
}

/// The build folder the check may read, made when it is not there.
/// What an earlier run built is read without the sources, so a folder
/// that holds anything refuses the pass.
fn build_folder(
    report: &mut FileAccessReport,
    checkout: &str,
    start: &str,
) -> io::Result<Option<PathBuf>> {
    let named = report
        .environment
        .get("CARGO_TARGET_DIR")
        .cloned()
        .flatten();
    let folder = named.map_or_else(
        || absolute(checkout, "target"),
        |folder| absolute(start, &folder),
    );
    let folder = PathBuf::from(inspect::resolve(&folder).path);
    match fs::read_dir(&folder) {
        Ok(entries) => {
            for entry in entries {
                if entry?.file_name() != "CACHEDIR.TAG" {
                    let detail = folder.display().to_string();
                    report.refuse(Reason::EarlierBuild, detail);
                    break;
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(&folder)?;
            // As cargo tags one it makes, so a later watched run knows
            // it for a build folder.
            fs::write(folder.join("CACHEDIR.TAG"), TAG)?;
        }
        Err(e) => return Err(e),
    }
    // One that holds the checkout would open all of it.
    Ok((!Path::new(checkout).starts_with(&folder)).then_some(folder))
}

/// The stamp a change made from now on is later than.
fn mark(folder: &Path) -> io::Result<Stamp> {
    let marker = folder.join("start");
    fs::write(&marker, "")?;
    let since = inspect::stamp(&marker)?;
    // File systems stamp changes in ticks.
    std::thread::sleep(std::time::Duration::from_millis(20));
    Ok(since)
}

/// Notes how the run ended and returns the status to pass on.
fn judge(report: &mut FileAccessReport, ended: &Ended, command: &str) -> u8 {
    let status = passed_on(ended.status);
    match ended.stopped {
        Some(reason) => {
            // The arguments may hold a secret; the report has them.
            report.refuse(reason, command);
            if reason == Reason::TimedOut {
                TIMED_OUT
            } else {
                status
            }
        }
        None => {
            if let Some(signal) = ended.status.signal() {
                report.refuse(Reason::Killed, format!("signal {signal}"));
            } else if status != 0 {
                report.refuse(Reason::Failed, format!("exit status {status}"));
            }
            status
        }
    }
}

/// Refuses a file of the input list that changed, or went, while the check
/// ran.
fn changed(report: &mut FileAccessReport, allowed: &Allowed, since: Stamp) {
    for path in allowed.files() {
        if inspect::stamp(path).map_or(true, |stamp| stamp > since) {
            report.refuse(Reason::InputChanged, path.display().to_string());
        }
    }
}

#[cfg(test)]
mod tests;
