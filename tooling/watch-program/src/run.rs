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

/// The processes of the group `group` that still run, as the folders
/// under `proc` tell them.
pub fn members(proc: &Path, group: u32) -> io::Result<Vec<u32>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(proc)? {
        let name = entry?.file_name();
        let Some(pid) = name.to_str().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        // A process that ended since the folder was listed has no file.
        let Ok(stat) = fs::read(proc.join(&name).join("stat")) else {
            continue;
        };
        // It holds the program's name, which need not be text.
        if running_in(&String::from_utf8_lossy(&stat), group) {
            found.push(pid);
        }
    }
    Ok(found)
}

/// Fails unless `proc` shows the ids of this process's PID namespace.
/// Another namespace's holds a group's processes under other ids, so
/// [`members`] would miss them.
pub fn require_own_ids(proc: &Path) -> io::Result<()> {
    let own = std::process::id().to_string();
    let why = match fs::read_link(proc.join("self")) {
        Ok(shown) if shown == Path::new(&own) => return Ok(()),
        Ok(_) => "shows the ids of another PID namespace".to_owned(),
        Err(e) => format!("does not show this process: {e}"),
    };
    let why = format!("{} {why}", proc.display());
    Err(io::Error::other(why))
}

/// Whether a `stat` line is of a process of `group` that has not ended.
/// The program's name may hold spaces and brackets, so the fields are
/// read after its last one.
fn running_in(stat: &str, group: u32) -> bool {
    let Some((_, rest)) = stat.rsplit_once(')') else {
        return false;
    };
    let mut fields = rest.split_whitespace();
    let state = fields.next();
    let its_group = fields.nth(1).and_then(|f| f.parse::<u32>().ok());
    !matches!(state, Some("Z" | "X")) && its_group == Some(group)
}

/// Kills every process of the group `group`. The standard library
/// signals no group, so `kill` does. The signal goes first, as `-KILL`:
/// procps 4.0.4 takes the first word that looks like a signal for one,
/// and the `-20` of a small group does.
fn kill_group(group: u32) -> io::Result<()> {
    let kill = Command::new("kill")
        .args(["-KILL", "--", &format!("-{group}")])
        .output()?;
    if kill.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&kill.stderr);
    let why = format!("cannot kill process group {group}: {}", why.trim_end());
    Err(io::Error::other(why))
}

/// Waits for `child`, the leader of its own process group, stopping
/// the group after `timeout`, or when processes outlive the leader. A
/// process that left the group is not seen.
pub fn supervise_group(mut child: Child, timeout: Duration) -> io::Result<Ended> {
    let group = Group {
        id: child.id(),
        proc: Path::new("/proc"),
        kill: kill_group,
    };
    let started = Instant::now();
    let clock = || {
        std::thread::sleep(POLL);
        started.elapsed()
    };
    wait_on_group(&mut child, &group, timeout, clock)
}

/// A process group: its id, the folder that tells its processes and
/// what kills them.
struct Group<'a, K> {
    id: u32,
    proc: &'a Path,
    kill: K,
}

impl<K: Fn(u32) -> io::Result<()>> Group<'_, K> {
    /// Kills the group, or says why it still runs.
    fn stop(&self) -> io::Result<()> {
        match (self.kill)(self.id) {
            // It ended in the meantime, so there was nothing to kill.
            Err(_) if members(self.proc, self.id).is_ok_and(|left| left.is_empty()) => Ok(()),
            killed => killed,
        }
    }
}

/// Waits for `child`, the leader of `group`. `clock` pauses between
/// two looks and tells the time since the start.
fn wait_on_group(
    child: &mut impl Running,
    group: &Group<'_, impl Fn(u32) -> io::Result<()>>,
    timeout: Duration,
    mut clock: impl FnMut() -> Duration,
) -> io::Result<Ended> {
    let mut now = Duration::ZERO;
    let status = loop {
        if let Some(status) = child.ended()? {
            break status;
        }
        if now > timeout {
            // The leader is stopped even when its group could not be.
            let killed = group.stop();
            let status = child.stop();
            killed?;
            return Ok(Ended {
                status: status?,
                stopped: Some(Reason::TimedOut),
            });
        }
        now = clock();
    };
    let ended_at = now;
    while !members(group.proc, group.id)?.is_empty() {
        if now.saturating_sub(ended_at) > GRACE {
            group.stop()?;
            return Ok(Ended {
                status,
                stopped: Some(Reason::ProcessLeftBehind),
            });
        }
        now = clock();
    }
    Ok(Ended {
        status,
        stopped: None,
    })
}

#[cfg(test)]
mod tests;
