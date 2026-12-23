use super::*;
use testkit::TempDir;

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

fn shell(dir: &TempDir, script: &str) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", script]);
    testkit::isolate(&mut command, dir.path());
    command
}

#[test]
fn a_run_that_ends_keeps_its_status() {
    let dir = TempDir::new().unwrap();
    let trace = dir.path().join("t");

    let ended = supervise(shell(&dir, "exit 3"), &trace, Duration::from_secs(60)).unwrap();

    assert_eq!((ended.status.code(), ended.stopped), (Some(3), None));
}

#[test]
fn a_run_past_its_time_is_stopped() {
    let dir = TempDir::new().unwrap();
    let trace = dir.path().join("t");

    let ended = supervise(
        shell(&dir, "exec sleep 60"),
        &trace,
        Duration::from_millis(50),
    )
    .unwrap();

    assert_eq!(ended.stopped, Some(Reason::TimedOut));
}

#[test]
fn a_run_whose_check_ended_but_runs_on_is_stopped() {
    let dir = TempDir::new().unwrap();
    let trace = dir.path().join("t");
    // Stands in for `strace`, which runs on while a tracee does.
    let script = format!(
        "echo '1 +++ exited with 0 +++' >> '{}'; exec sleep 60",
        trace.display()
    );

    let ended = supervise(shell(&dir, &script), &trace, Duration::from_secs(60)).unwrap();

    assert_eq!(ended.stopped, Some(Reason::ProcessLeftBehind));
}
