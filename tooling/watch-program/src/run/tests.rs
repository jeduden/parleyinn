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
