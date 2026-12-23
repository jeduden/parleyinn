//! Runs a check under `strace` and stops what it left behind.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::report::Reason;

/// The traced calls: every one that names a file, starts or ends a
/// process or reaches an address, and those that hide an open.
const CALLS: &str =
    "%file,%process,%network,getdents64,fchdir,io_uring_setup,ptrace,open_by_handle_at";

/// How long processes may outlive the check before they count as left
/// behind, while `strace` finishes its own work.
const GRACE: Duration = Duration::from_secs(1);

const POLL: Duration = Duration::from_millis(10);

/// The `strace` command that runs `check` and writes `trace`.
pub fn strace(check: &[String], env: &BTreeMap<String, Option<String>>, trace: &Path) -> Command {
    let mut command = Command::new("strace");
    command
        .args(["-f", "-q", "-xx", "-y", "-s", "65536"])
        .args(["--seccomp-bpf", "--kill-on-exit", "-e"])
        .arg(format!("trace={CALLS}"))
        .arg("-o")
        .arg(trace)
        .arg("--")
        .args(check)
        .env_clear()
        .envs(env.iter().filter_map(|(k, v)| Some((k, v.as_ref()?))))
        .stdin(Stdio::null());
    command
}

/// Whether a trace shows that its first process, the check's, ended.
#[derive(Default)]
struct Root {
    pid: Option<String>,
    partial: Vec<u8>,
}

impl Root {
    fn ended_in(&mut self, bytes: &[u8]) -> bool {
        self.partial.extend_from_slice(bytes);
        let Some(end) = self.partial.iter().rposition(|&b| b == b'\n') else {
            return false;
        };
        let whole: Vec<u8> = self.partial.drain(..=end).collect();
        String::from_utf8_lossy(&whole).lines().any(|line| {
            let Some((pid, rest)) = line.split_once(' ') else {
                return false;
            };
            let root = self.pid.get_or_insert_with(|| pid.to_owned());
            let rest = rest.trim_start();
            root == pid && (rest.starts_with("+++ exited") || rest.starts_with("+++ killed"))
        })
    }
}

/// How the run under `strace` ended.
pub struct Ended {
    /// `strace`'s status, the check's own unless it was stopped.
    pub status: ExitStatus,
    /// Why it was stopped, when it was.
    pub stopped: Option<Reason>,
}

/// Starts `command` and waits for it, stopping it after `timeout`, or
/// when processes outlive the check's first one.
pub fn supervise(mut command: Command, trace: &Path, timeout: Duration) -> io::Result<Ended> {
    fs::File::create(trace)?;
    let mut written = fs::File::open(trace)?;
    let mut child = command.spawn()?;
    let started = Instant::now();
    let clock = || {
        std::thread::sleep(POLL);
        started.elapsed()
    };
    wait_on(&mut child, &mut written, timeout, clock)
}

/// What waiting asks of the process that runs.
trait Running {
    fn ended(&mut self) -> io::Result<Option<ExitStatus>>;
    /// Kills it and waits for its status.
    fn stop(&mut self) -> io::Result<ExitStatus>;
}

impl Running for Child {
    fn ended(&mut self) -> io::Result<Option<ExitStatus>> {
        self.try_wait()
    }

    fn stop(&mut self) -> io::Result<ExitStatus> {
        self.kill()?;
        self.wait()
    }
}

/// Waits for `child`, whose trace is read from `written`. `clock`
/// pauses between two looks and tells the time since the start.
fn wait_on(
    child: &mut impl Running,
    written: &mut impl Read,
    timeout: Duration,
    mut clock: impl FnMut() -> Duration,
) -> io::Result<Ended> {
    let mut now = Duration::ZERO;
    let mut root = Root::default();
    let mut ended_at = None;
    let stopped = loop {
        if let Some(status) = child.ended()? {
            return Ok(Ended {
                status,
                stopped: None,
            });
        }
        let mut bytes = Vec::new();
        written.read_to_end(&mut bytes)?;
        if root.ended_in(&bytes) {
            ended_at = Some(now);
        }
        if ended_at.is_some_and(|at| now.saturating_sub(at) > GRACE) {
            break Reason::ProcessLeftBehind;
        }
        if now > timeout {
            break Reason::TimedOut;
        }
        now = clock();
    };
    Ok(Ended {
        status: child.stop()?,
        stopped: Some(stopped),
    })
}

#[cfg(test)]
mod tests;
