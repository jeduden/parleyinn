use super::*;
use std::os::unix::process::ExitStatusExt;

#[test]
fn the_check_runs_under_strace_with_only_the_named_variables() {
    let env = BTreeMap::from([
        ("A".to_owned(), Some("1".to_owned())),
        ("B".to_owned(), None),
    ]);

    let command = strace(&["true".to_owned()], &env, Path::new("/t"));

    let args: Vec<_> = command.get_args().collect();
    assert_eq!(command.get_program(), "strace");
    let text: Vec<_> = args.iter().filter_map(|a| a.to_str()).collect();
    assert_eq!(
        text,
        [
            "-f",
            "-q",
            "-xx",
            "-y",
            "-s",
            "65536",
            "--seccomp-bpf",
            "--kill-on-exit",
            "-e",
            "trace=%file,%process,%network,getdents64,fchdir,io_uring_setup,ptrace,open_by_handle_at",
            "-o",
            "/t",
            "--",
            "true",
        ]
    );
    let set: Vec<_> = command.get_envs().collect();
    assert_eq!(set, [("A".as_ref(), Some("1".as_ref()))]);
}

#[test]
fn only_the_first_processes_end_is_the_checks() {
    let mut root = Root::default();

    assert!(!root.ended_in(b"5  execve() = 0\n6  +++ exited with 0 +++\nnote\n5 +++ ex"));
    assert!(!root.ended_in(b"ited"));
    assert!(root.ended_in(b" with 0 +++\n"));
    assert!(root.ended_in(b"5 +++ killed by SIGKILL +++\n"));
}

/// A process that ends on its `ends`th look, and records its stop.
struct Fake {
    ends: u32,
    stopped: bool,
}

impl Running for Fake {
    fn ended(&mut self) -> io::Result<Option<ExitStatus>> {
        self.ends = self.ends.saturating_sub(1);
        Ok((self.ends == 0).then(|| ExitStatus::from_raw(3 << 8)))
    }

    fn stop(&mut self) -> io::Result<ExitStatus> {
        self.stopped = true;
        Ok(ExitStatus::from_raw(9))
    }
}

/// Waits on a fake that ends on its `ends`th look, each pause one
/// second long.
fn wait(ends: u32, trace: &str, timeout: u64) -> (Ended, bool) {
    let mut child = Fake {
        ends,
        stopped: false,
    };
    let mut seconds = 0;
    let clock = || {
        seconds += 1;
        Duration::from_secs(seconds)
    };
    let timeout = Duration::from_secs(timeout);
    let ended = wait_on(&mut child, &mut trace.as_bytes(), timeout, clock).unwrap();
    (ended, child.stopped)
}

#[test]
fn a_run_that_ends_keeps_its_status() {
    let (ended, stopped) = wait(2, "", 60);

    assert_eq!((ended.status.code(), ended.stopped), (Some(3), None));
    assert!(!stopped);
}

#[test]
fn a_run_past_its_time_is_stopped() {
    let (ended, stopped) = wait(100, "1 execve() = 0\n", 5);

    assert_eq!(ended.stopped, Some(Reason::TimedOut));
    assert!(stopped);
}

#[test]
fn a_run_whose_check_ended_but_runs_on_is_stopped() {
    let (ended, stopped) = wait(100, "1 +++ exited with 0 +++\n", 60);

    assert_eq!(ended.stopped, Some(Reason::ProcessLeftBehind));
    assert!(stopped);
}

#[test]
fn a_real_process_is_waited_for_to_its_end() {
    let dir = testkit::TempDir::new().unwrap();
    let mut command = Command::new("true");
    testkit::isolate(&mut command, dir.path());
    let trace = dir.path().join("trace");

    // A deadline no loaded machine reaches.
    let ended = supervise(command, &trace, Duration::from_secs(600)).unwrap();

    assert_eq!((ended.status.code(), ended.stopped), (Some(0), None));
}

#[test]
fn a_process_counts_for_its_group_until_it_ends() {
    let dir = testkit::TempDir::new().unwrap();
    let stats: [(&str, &[u8]); 5] = [
        ("1", b"1 (a) b) S 0 7 7"),
        ("2", b"2 (z) Z 0 7 7"),
        ("3", b"3 (o) R 0 8 8"),
        ("4", b"torn"),
        ("6", b"6 (\xff) S 0 7 7"),
    ];
    for (pid, stat) in stats {
        std::fs::create_dir(dir.path().join(pid)).unwrap();
        std::fs::write(dir.path().join(pid).join("stat"), stat).unwrap();
    }
    // Gone since it was listed, and no process at all.
    std::fs::create_dir(dir.path().join("5")).unwrap();
    std::fs::create_dir(dir.path().join("self")).unwrap();

    let mut found = members(dir.path(), 7).unwrap();
    found.sort_unstable();
    assert_eq!(found, [1, 6], "a name need not be text");
    assert!(members(&dir.path().join("none"), 7).is_err());
}

#[test]
fn a_process_table_must_show_this_process_under_its_own_id() {
    let dir = testkit::TempDir::new().unwrap();
    let link = dir.path().join("self");
    let shows = |id: u32| {
        std::os::unix::fs::symlink(id.to_string(), &link).unwrap();
        let seen = require_own_ids(dir.path());
        std::fs::remove_file(&link).unwrap();
        seen
    };
    let own = std::process::id();

    assert!(shows(own).is_ok());
    let other = shows(own + 1).unwrap_err().to_string();
    assert!(other.contains("another PID namespace"), "{other}");
    let none = require_own_ids(dir.path()).unwrap_err().to_string();
    assert!(none.contains("does not show this process: "), "{none}");
    assert!(none.ends_with("(os error 2)"), "{none}");
}

fn group(script: &str, timeout: Duration) -> Ended {
    use std::os::unix::process::CommandExt;
    let child = Command::new("sh")
        .args(["-c", script])
        .process_group(0)
        .spawn()
        .unwrap();
    supervise_group(child, timeout).unwrap()
}

#[test]
fn a_group_is_waited_for_and_stopped_when_it_lingers_or_outruns_its_time() {
    let long = Duration::from_secs(60);
    let done = group("exit 3", long);
    assert_eq!((done.status.code(), done.stopped), (Some(3), None));

    let left = group("sleep 60 & exit 0", long);
    assert_eq!(left.stopped, Some(Reason::ProcessLeftBehind));

    let slow = group("sleep 60", Duration::from_millis(50));
    assert_eq!(slow.stopped, Some(Reason::TimedOut));
}

/// A group of one process that stays, under a process table in `proc`.
fn a_lingering_group(proc: &Path) {
    std::fs::create_dir(proc.join("1")).unwrap();
    std::fs::write(proc.join("1/stat"), "1 (a) S 0 7 7").unwrap();
}

/// Waits for a leader that ends on its `ends`th look, a second a look.
fn waited(
    ends: u32,
    proc: &Path,
    kill: impl Fn(u32) -> io::Result<()>,
) -> (io::Result<Ended>, bool) {
    let mut child = Fake {
        ends,
        stopped: false,
    };
    let group = Group { id: 7, proc, kill };
    let mut seconds = 0;
    let clock = || {
        seconds += 1;
        Duration::from_secs(seconds)
    };
    let ended = wait_on_group(&mut child, &group, Duration::from_secs(3), clock);
    (ended, child.stopped)
}

#[test]
fn a_process_that_ends_within_the_grace_time_is_not_left_behind() {
    let dir = testkit::TempDir::new().unwrap();
    a_lingering_group(dir.path());
    let mut leader = Fake {
        ends: 2,
        stopped: false,
    };
    let group = Group {
        id: 7,
        proc: dir.path(),
        kill: |_| Err(io::Error::other("killed")),
    };
    // Each pause is one grace time long. The leader ends after the
    // first, its process after the look at the end of the second.
    let mut pauses = 0;
    let clock = || {
        pauses += 1;
        if pauses == 3 {
            std::fs::remove_dir_all(dir.path().join("1")).unwrap();
        }
        GRACE * pauses
    };

    let ended = wait_on_group(&mut leader, &group, Duration::from_secs(60), clock).unwrap();

    assert_eq!(ended.stopped, None);
}

#[test]
fn a_group_that_cannot_be_killed_or_read_is_an_error() {
    let dir = testkit::TempDir::new().unwrap();
    let none = dir.path().join("none");
    let cannot: fn(u32) -> io::Result<()> = |_| Err(io::Error::other("no kill"));
    a_lingering_group(dir.path());

    // A table that cannot be read does not show that the group is gone.
    for proc in [dir.path(), &none] {
        let (slow, stopped) = waited(100, proc, cannot);
        assert_eq!(slow.err().unwrap().to_string(), "no kill");
        assert!(stopped, "the leader is stopped all the same");
    }
    let left = waited(1, dir.path(), cannot).0;
    assert_eq!(left.err().unwrap().to_string(), "no kill");
    assert!(waited(1, &none, cannot).0.is_err());
}

#[test]
fn a_kill_that_fails_for_a_group_with_nothing_left_is_no_error() {
    let dir = testkit::TempDir::new().unwrap();
    // The group's last process ends between the look and the kill.
    let late = |_| {
        std::fs::remove_dir_all(dir.path().join("1")).unwrap();
        Err(io::Error::other("no kill"))
    };
    for (ends, stopped) in [(100, Reason::TimedOut), (1, Reason::ProcessLeftBehind)] {
        a_lingering_group(dir.path());

        let ended = waited(ends, dir.path(), late).0.unwrap();

        assert_eq!(ended.stopped, Some(stopped));
    }
}

#[test]
fn a_kill_that_fails_says_what_kill_printed() {
    // The kernel gives no process an id this high.
    let error = kill_group(i32::MAX.unsigned_abs()).unwrap_err().to_string();

    let printed = error.strip_prefix("cannot kill process group 2147483647: ");
    // Its words follow the host's language; the id in them does not.
    assert!(
        printed.is_some_and(|p| p.contains("-2147483647")),
        "{error}"
    );
}

#[test]
fn a_group_past_its_time_or_outliving_its_leader_is_killed() {
    let dir = testkit::TempDir::new().unwrap();
    let kill: fn(u32) -> io::Result<()> = |_| Ok(());

    let (slow, stopped) = waited(100, dir.path(), kill);
    assert_eq!(slow.unwrap().stopped, Some(Reason::TimedOut));
    assert!(stopped, "the leader is waited for");
    a_lingering_group(dir.path());
    let left = waited(1, dir.path(), kill).0.unwrap();
    assert_eq!(left.stopped, Some(Reason::ProcessLeftBehind));
}
