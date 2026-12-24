use super::*;
use std::os::unix::process::ExitStatusExt;
use testkit::TempDir;

#[test]
fn an_error_names_what_failed_and_keeps_its_cause() {
    use std::error::Error as _;
    let io = Error::Io("open the checkout", io::Error::other("gone"));

    assert_eq!(io.to_string(), "cannot open the checkout");
    assert_eq!(io.source().unwrap().to_string(), "gone");
    assert_eq!(io.status(), 125);
    assert_eq!(
        Error::NotWatched.to_string(),
        "strace did not run the check"
    );
    assert_eq!(
        Error::NotFound("x".to_owned()).to_string(),
        "command not found: x"
    );
    assert_eq!(Error::NotFound("x".to_owned()).status(), 127);
    let usage = Error::Usage("no --report".into());
    assert!(usage.to_string().starts_with("no --report\nusage: "));
    assert_eq!(usage.status(), 2);
    assert!(usage.source().is_none());
    assert!(Error::NotWatched.source().is_none());
}

#[test]
fn a_variable_is_given_as_text_or_refused() {
    use std::os::unix::ffi::OsStringExt;
    let var = |name: &str| match name {
        "PATH" => Some(OsString::from("/bin")),
        "ODD" => Some(OsString::from_vec(vec![0xff])),
        _ => None,
    };
    let mut report = FileAccessReport::default();

    environment(&["ODD".to_owned()], var, &mut report);

    assert_eq!(report.environment["PATH"].as_deref(), Some("/bin"));
    assert_eq!(report.environment["HOME"], None);
    assert_eq!(report.environment["ODD"], None);
    let reasons: Vec<Reason> = report.not_stored.iter().map(|n| n.reason).collect();
    assert_eq!(reasons, [Reason::EnvironmentUnreadable]);
}

#[test]
fn without_a_tmpdir_the_systems_temporary_folder_is_used() {
    assert_eq!(temporary(&|_: &str| None), std::env::temp_dir());
}

#[test]
fn a_command_is_searched_on_the_path_and_each_miss_is_named() {
    let (program, missed) = find("sh", "/nonexistent:/bin", "/w").unwrap();

    assert_eq!(program, "/bin/sh");
    assert_eq!(missed, ["/nonexistent/sh"]);
    assert_eq!(find("a/b", "", "/w").unwrap().0, "/w/a/b");
    assert!(matches!(
        find("no-such-program", "/bin", "/w"),
        Err(Error::NotFound(_))
    ));
}

fn trace_of(text: &str, stopped: bool) -> (Vec<Event>, FileAccessReport) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("trace");
    fs::write(&path, text).unwrap();
    let mut report = FileAccessReport::default();
    let events = events(&path, stopped, &mut report).unwrap();
    (events, report)
}

#[test]
fn only_a_stopped_runs_last_line_may_be_cut_short() {
    let text = "1 +++ exited with 0 +++\n1 open(";

    assert!(trace_of(text, true).1.not_stored.is_empty());
    assert_eq!(trace_of(text, false).1.not_stored.len(), 1);
}

#[test]
fn the_first_processes_end_is_the_checks_outcome() {
    for (text, status, refused) in [
        ("1 +++ exited with 0 +++", Some(0), None),
        (
            "1 a() = 0\n2 +++ exited with 9 +++\n1 +++ exited with 4 +++",
            Some(4),
            Some(Reason::Failed),
        ),
        (
            "1 +++ killed by SIGKILL +++",
            Some(128),
            Some(Reason::Killed),
        ),
        ("1 a() = 0", None, None),
        ("", None, None),
    ] {
        let (events, mut report) = trace_of(text, false);

        assert_eq!(outcome(&events, &mut report), status, "{text}");
        assert_eq!(
            report.not_stored.first().map(|n| n.reason),
            refused,
            "{text}"
        );
    }
}

/// A run of the watch program whose `strace` writes `trace` and ends
/// with `status`, stopped for `stopped`.
struct Faked {
    dir: TempDir,
    trace: String,
    status: i32,
    stopped: Option<Reason>,
    env: Vec<(&'static str, String)>,
    command: &'static str,
    argument: Option<&'static str>,
    /// The step of the `strace` run that goes wrong.
    fails: Option<&'static str>,
}

impl Faked {
    fn new(trace: &str) -> Self {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("proc/fd")).unwrap();
        fs::create_dir_all(dir.path().join("proc/fdinfo")).unwrap();
        Self {
            dir,
            trace: trace.to_owned(),
            status: 0,
            stopped: None,
            env: Vec::new(),
            command: "/bin/true",
            argument: None,
            fails: None,
        }
    }

    fn run(&self) -> (Result<u8, Error>, serde_json::Value, String) {
        let mut terminal = Vec::new();
        let status = self.run_to(&mut terminal);
        // No report is null; one that is there must be whole.
        let path = self.dir.path().join("report.json");
        let report = if path.is_file() {
            serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
        } else {
            serde_json::Value::Null
        };
        (status, report, String::from_utf8(terminal).unwrap())
    }

    fn run_to(&self, terminal: &mut impl Write) -> Result<u8, Error> {
        let root = self.dir.path().canonicalize().unwrap();
        let report = root.join("report.json");
        let mut args = [
            "--checkout",
            root.to_str().unwrap(),
            "--report",
            report.to_str().unwrap(),
            "--",
            self.command,
        ]
        .map(str::to_owned)
        .to_vec();
        args.extend(self.argument.map(str::to_owned));
        let host = Host {
            var: |name: &str| {
                let set = self.env.iter().find(|(n, _)| *n == name);
                match set {
                    Some((_, value)) => Some(OsString::from(value)),
                    None => (name == "TMPDIR").then(|| root.clone().into_os_string()),
                }
            },
            run: |_: Command, trace: &Path, _: Duration| {
                if self.fails == Some("strace") {
                    return Err(io::Error::other("no strace"));
                }
                fs::write(trace, &self.trace)?;
                if self.fails == Some("trace") {
                    fs::remove_file(trace)?;
                }
                Ok(Ended {
                    // A wait status: the exit code in the second byte,
                    // a signal in the first.
                    status: std::process::ExitStatus::from_raw(self.status),
                    stopped: self.stopped,
                })
            },
            process: &root.join("proc"),
        };
        main_on(args, &root, &host, terminal)
    }
}

#[test]
fn a_watched_pass_writes_its_report_and_says_nothing() {
    let (status, report, terminal) = Faked::new("1 +++ exited with 0 +++\n").run();

    assert_eq!(status.unwrap(), 0);
    assert_eq!(report["complete"], true);
    assert_eq!(report["command"][0], "/bin/true");
    assert_eq!(terminal, "");
}

#[test]
fn a_step_of_the_watch_that_fails_is_named_and_leaves_no_report() {
    for (step, told) in [
        ("fd", "list the open descriptors"),
        ("temp", "make a temporary folder"),
        ("strace", "run the check under strace"),
        ("trace", "read the trace"),
    ] {
        let mut faked = Faked::new("1 +++ exited with 0 +++\n");
        match step {
            "fd" => fs::remove_dir(faked.dir.path().join("proc/fd")).unwrap(),
            "temp" => faked.env = vec![("TMPDIR", "/nonexistent".to_owned())],
            _ => faked.fails = Some(step),
        }

        let (status, report, _) = faked.run();

        let error = status.unwrap_err().to_string();
        assert!(error.contains(told), "{step}: {error}");
        assert!(report.is_null(), "{step}");
    }
}

#[test]
fn what_the_machine_shows_is_named_on_the_terminal() {
    let mut faked = Faked::new("1 +++ exited with 2 +++\n");
    faked.status = 2 << 8;
    faked.env = vec![("CARGO_TARGET_DIR", "/elsewhere".to_owned())];
    fs::write(faked.dir.path().join("proc/fd/7"), "").unwrap();
    fs::write(faked.dir.path().join("proc/fdinfo/7"), "flags:\t0").unwrap();

    let (status, report, terminal) = faked.run();

    assert_eq!(status.unwrap(), 2);
    assert_eq!(report["complete"], false);
    let named: Vec<_> = terminal
        .lines()
        .map(|line| {
            let rest = line.strip_prefix("watch-program: pass not stored, ");
            rest.and_then(|r| r.split_once(": ")).map(|(name, _)| name)
        })
        .collect();
    assert_eq!(
        named,
        [
            Some("failed"),
            Some("handed-open-file"),
            Some("other-checkout")
        ],
        "{terminal}"
    );
}

#[test]
fn a_stopped_run_takes_its_status_from_the_checks_end() {
    for (trace, stopped, status) in [
        ("1 +++ exited with 5 +++\n", Reason::ProcessLeftBehind, 5),
        ("1 a() = 0\n", Reason::ProcessLeftBehind, NOT_RUN),
        ("1 +++ exited with 0 +++\n", Reason::TimedOut, TIMED_OUT),
    ] {
        let mut faked = Faked::new(trace);
        faked.stopped = Some(stopped);

        let (got, report, terminal) = faked.run();

        assert_eq!(got.unwrap(), status, "{trace}");
        let named = format!("pass not stored, {}: /bin/true", stopped.name());
        assert!(terminal.contains(&named), "{terminal}");
        let reasons = report["not_stored"].as_array().unwrap();
        let detail =
            |r: &serde_json::Value| r["reason"] == stopped.name() && r["detail"] == "/bin/true";
        assert!(reasons.iter().any(detail), "{report}");
        assert_eq!(report["complete"], false);
    }
}

#[test]
fn a_status_the_check_did_not_give_is_passed_on() {
    // A signal, and `strace` ending neither way.
    for (status, expected) in [(9, 137), (0x7f, u8::MAX)] {
        let mut faked = Faked::new("1 +++ killed by SIGKILL +++\n");
        faked.status = status;

        let (got, _, _) = faked.run();

        assert_eq!(got.unwrap(), expected, "{status}");
    }
}

#[test]
fn a_run_with_no_trace_is_not_watched() {
    let (status, report, _) = Faked::new("").run();

    assert!(matches!(status, Err(Error::NotWatched)));
    assert!(report.is_null());
}

#[test]
fn a_bad_command_line_or_a_missing_checkout_is_an_error() {
    let args = ["--checkout", "/nonexistent", "--report", "r", "--", "true"].map(str::to_owned);
    let mut terminal = Vec::new();

    let missing = main_with(
        args,
        Path::new("/"),
        |_| None,
        Path::new("/proc/self"),
        &mut terminal,
    );
    let usage = main_with(
        Vec::new(),
        Path::new("/"),
        |_| None,
        Path::new("/proc/self"),
        &mut terminal,
    );

    assert!(matches!(missing, Err(Error::Io("open the checkout", _))));
    assert!(matches!(usage, Err(Error::Usage(_))));
}

#[test]
fn a_name_tried_on_the_path_and_missed_is_in_the_report() {
    let mut faked = Faked::new("1 +++ exited with 0 +++\n");
    faked.env = vec![("PATH", "/nonexistent:/bin".to_owned())];
    faked.command = "true";

    let (status, report, _) = faked.run();

    assert_eq!(status.unwrap(), 0);
    assert_eq!(report["names"]["/nonexistent/true"]["kind"], "absent");
}

#[test]
fn a_file_on_the_path_that_cannot_run_is_passed_over() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("sh"), "").unwrap();
    let first = dir.path().display().to_string();

    let (program, missed) = find("sh", &format!("{first}:/bin"), "/w").unwrap();

    assert_eq!(program, "/bin/sh");
    assert_eq!(missed, [format!("{first}/sh")]);
}

#[test]
fn a_build_folder_reached_out_of_the_checkout_is_named() {
    for folder in ["../other", "link/target", "sub/../../other"] {
        let mut faked = Faked::new("1 +++ exited with 0 +++\n");
        faked.env = vec![("CARGO_TARGET_DIR", folder.to_owned())];
        std::os::unix::fs::symlink("..", faked.dir.path().join("link")).unwrap();

        let (_, report, terminal) = faked.run();

        assert_eq!(
            report["not_stored"][0]["reason"], "other-checkout",
            "{folder}: {terminal}"
        );
    }
}

#[test]
fn a_build_folder_inside_the_checkout_is_not() {
    let mut faked = Faked::new("1 +++ exited with 0 +++\n");
    faked.env = vec![("CARGO_TARGET_DIR", "sub/../target".to_owned())];

    let (_, _, terminal) = faked.run();

    assert_eq!(terminal, "");
}

#[test]
fn a_report_that_cannot_be_written_is_an_error() {
    let mut faked = Faked::new("1 +++ exited with 0 +++\n");
    fs::create_dir(faked.dir.path().join("report.json")).unwrap();
    faked.command = "/bin/true";

    let (status, _, _) = faked.run();

    assert!(matches!(status, Err(Error::Io("write the report", _))));
}

/// A terminal that takes nothing.
struct Shut;

impl Write for Shut {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("shut"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_terminal_that_cannot_be_written_to_is_an_error() {
    let faked = Faked::new("1 +++ exited with 2 +++\n");

    let status = faked.run_to(&mut Shut);

    assert!(matches!(status, Err(Error::Io("write to the terminal", _))));
}

#[test]
fn a_stopped_runs_detail_holds_no_argument_and_the_report_is_private() {
    let mut faked = Faked::new("1 +++ exited with 0 +++\n");
    faked.stopped = Some(Reason::TimedOut);
    faked.argument = Some("secret");

    let (_, report, terminal) = faked.run();

    assert!(!terminal.contains("secret"), "{terminal}");
    assert_eq!(report["command"][1], "secret");
}

#[test]
fn the_report_is_the_users_alone() {
    let faked = Faked::new("1 +++ exited with 0 +++\n");

    faked.run().0.unwrap();

    let mode = fs::metadata(faked.dir.path().join("report.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn the_scratch_folder_is_the_users_alone_and_goes() {
    let dir = TempDir::new().unwrap();

    let scratch = Scratch::new(dir.path()).unwrap();

    let path = scratch.0.clone();
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    drop(scratch);
    assert!(!path.exists());
}

#[test]
fn a_scratch_folder_a_killed_run_left_is_passed_over() {
    let dir = TempDir::new().unwrap();
    let killed = Scratch::new(dir.path()).unwrap();
    let left = killed.0.join("trace");
    fs::write(&left, "left").unwrap();
    // A killed run removes nothing.
    std::mem::forget(killed);

    Scratch::new(dir.path()).unwrap().close().unwrap();

    assert_eq!(fs::read_to_string(&left).unwrap(), "left");
}

#[test]
fn two_scratch_folders_at_once_are_two_different_ones() {
    let dir = TempDir::new().unwrap();

    let first = Scratch::new(dir.path()).unwrap();
    let second = Scratch::new(dir.path()).unwrap();

    assert_ne!(first.0, second.0);
}

#[test]
fn a_scratch_folder_that_cannot_be_removed_is_an_error() {
    let dir = TempDir::new().unwrap();
    let scratch = Scratch::new(dir.path()).unwrap();
    fs::remove_dir(&scratch.0).unwrap();

    let error = scratch.close().unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

#[test]
fn a_check_not_restricted_ends_as_not_run_and_keeps_its_cause() {
    use std::error::Error as _;
    let cause = lock::RestrictError::NotStarted(io::Error::other("gone"));
    let error = Error::Restrict(cause);

    assert_eq!(error.to_string(), "cannot start the restricted check");
    assert_eq!(error.source().unwrap().to_string(), "gone");
    assert_eq!(error.status(), 125);
}
