use super::*;
use crate::suite::SUITE;
use std::env;

/// This test executable, which runs no test and exits 0 when its filter
/// matches none: a program every platform the suite runs on has.
fn quiet() -> (std::path::PathBuf, [&'static str; 2]) {
    (
        env::current_exe().unwrap(),
        ["--exact", "no_test_has_this_name"],
    )
}

#[test]
fn time_program_times_a_program_that_exits_successfully() {
    let (program, args) = quiet();

    let took = time_program(&program, &args, DEADLINE).unwrap();

    assert!(took > Duration::ZERO);
}

#[test]
fn time_program_refuses_a_program_that_exits_unsuccessfully() {
    let (program, _) = quiet();

    let err = time_program(&program, &["--no-such-flag"], DEADLINE).unwrap_err();

    assert!(err.contains(" --no-such-flag exited "), "{err}");
}

#[test]
fn time_program_names_a_program_it_cannot_start() {
    let err = time_program(Path::new("/no/such/program"), &[], DEADLINE).unwrap_err();

    assert!(err.starts_with("start /no/such/program: "), "{err}");
}

/// A test the deadline test starts as a program of its own, and which
/// holds still for longer than that test's deadline: ignored, so no
/// run of the suite starts it.
#[test]
#[ignore = "run only as the program the deadline test times"]
fn holds_still_past_the_deadline() {
    thread::sleep(Duration::from_secs(5));
}

#[test]
fn time_program_gives_up_at_its_deadline() {
    let program = env::current_exe().unwrap();
    let args = [
        "--exact",
        "measure::tests::holds_still_past_the_deadline",
        "--ignored",
    ];

    let err = time_program(&program, &args, Duration::from_millis(50)).unwrap_err();

    assert!(err.ends_with(" did not exit within 50ms"), "{err}");
}

#[test]
fn time_benchmark_times_each_benchmark_over_its_fixture() {
    const QUIET: [&str; 2] = ["--exact", "no_test_has_this_name"];
    let (program, _) = quiet();
    let shared = Shared::default();
    // A planned check's fixture needs a core that plans: see below. A
    // restore block's needs one that pins: see its own tests. One of
    // recorded runs needs one that ingests: see below.
    for b in SUITE.iter().filter(|b| {
        !matches!(
            b.fixture,
            Fixture::PlannedCheck { .. }
                | Fixture::RestoreBlock { .. }
                | Fixture::JoinedRooms { .. }
                | Fixture::RecordedRuns { .. }
        )
    }) {
        let b = *b;
        let fixture = match b.fixture {
            Fixture::Search { lines, .. } => Fixture::Search {
                lines,
                prepare: &QUIET,
            },
            other => other,
        };
        let quiet_benchmark = Benchmark {
            args: &QUIET,
            fixture,
            ..b
        };

        let took = time_benchmark(&program, &quiet_benchmark, DEADLINE, &shared).unwrap();

        assert!(took > Duration::ZERO, "{}", b.name);
    }
}

#[test]
fn time_program_fed_hands_its_input_and_fails_as_time_program_does() {
    let (program, args) = quiet();

    let took = time_program_fed(&program, &args, &[], b"{}".to_vec(), DEADLINE).unwrap();
    assert!(took > Duration::ZERO);
    let err =
        time_program_fed(&program, &["--no-such-flag"], &[], Vec::new(), DEADLINE).unwrap_err();
    assert!(err.contains(" --no-such-flag exited "), "{err}");
    let err = time_program_fed(
        Path::new("/no/such/program"),
        &[],
        &[],
        Vec::new(),
        DEADLINE,
    )
    .unwrap_err();
    assert!(err.starts_with("start /no/such/program: "), "{err}");
}

#[test]
fn time_program_in_sets_the_variables_it_is_given() {
    let (program, _) = quiet();
    let env = [("PARINN_BENCHMARK_PROBE", std::path::PathBuf::from("x"))];

    let err = time_program_in(&program, &["--no-such-flag"], &env, DEADLINE).unwrap_err();

    assert!(err.contains(" --no-such-flag exited "), "{err}");
}

#[test]
fn sample_discards_one_warm_up_and_keeps_the_rest_in_nanoseconds() {
    let mut calls = 0_u64;
    let mut time = |_: &Benchmark| {
        calls += 1;
        Ok(Duration::from_micros(calls))
    };

    let samples = sample(&SUITE[0], 3, &mut time).unwrap();

    assert_eq!(samples, [2000, 3000, 4000]);
}

/// A timer whose first `n` samples succeed and whose others fail.
fn failing_after(n: u32) -> impl FnMut(&Benchmark) -> Result<Duration, String> {
    let mut calls = 0;
    move |_| {
        calls += 1;
        if calls > n {
            Err("it broke".to_owned())
        } else {
            Ok(Duration::from_nanos(1))
        }
    }
}

#[test]
fn sample_names_the_benchmark_when_a_sample_fails() {
    // The warm-up failing, and a kept sample failing.
    for n in [0, 2] {
        assert_eq!(
            sample(&SUITE[0], 3, &mut failing_after(n)),
            Err("core_start_up: it broke".to_owned())
        );
    }
}

#[test]
fn sample_saturates_a_time_too_long_for_nanoseconds() {
    let mut time = |_: &Benchmark| Ok(Duration::MAX);

    assert_eq!(sample(&SUITE[0], 1, &mut time), Ok(vec![u64::MAX]));
}

#[test]
fn a_hook_sample_whose_handler_counted_an_overrun_is_an_error() {
    let base = testkit::TempDir::new().unwrap();
    let home = fixture::Home::with_transcript(base.path(), "x\n").unwrap();
    assert_eq!(unexceeded(&home, "hook_session_start"), Ok(()));

    let audit = home.env()[1].1.join("audit");
    std::fs::create_dir_all(&audit).unwrap();
    std::fs::write(
        audit.join("audit-000001.jsonl"),
        "{\"counter\":\"hook_budget_exceeded\"}\n",
    )
    .unwrap();

    assert_eq!(
        unexceeded(&home, "hook_session_start"),
        Err(Attempt::Overran("hook_session_start: the handler counted hook_budget_exceeded: it overran its hook budget".to_owned()))
    );
}

/// Takes the samples `outcomes` gives, one per attempt, counting the
/// pauses between them.
fn retry(
    attempts: usize,
    outcomes: &[Result<Duration, Attempt>],
) -> (Result<Duration, String>, usize, usize) {
    let (mut calls, mut pauses) = (0, 0);
    let took = retried(
        attempts,
        |_| pauses += 1,
        || {
            calls += 1;
            match &outcomes[calls - 1] {
                Ok(d) => Ok(*d),
                Err(Attempt::Overran(e)) => Err(Attempt::Overran(format!("{e} {calls}"))),
                Err(Attempt::Failed(e)) => Err(Attempt::Failed(e.clone())),
            }
        },
    );

    (took, calls, pauses)
}

fn overran() -> Result<Duration, Attempt> {
    Err(Attempt::Overran("overran".to_owned()))
}

fn seven() -> Result<Duration, Attempt> {
    Ok(Duration::from_millis(7))
}

#[test]
fn a_sample_whose_handler_overran_is_taken_again_after_a_pause_each_time() {
    assert_eq!(
        retry(4, &[overran(), seven()]),
        (Ok(Duration::from_millis(7)), 2, 1)
    );
    assert_eq!(
        retry(4, &[overran(), overran(), overran(), seven()]),
        (Ok(Duration::from_millis(7)), 4, 3)
    );
}

#[test]
fn a_handler_that_overruns_every_time_is_an_error_after_the_last_attempt() {
    let (took, calls, pauses) = retry(3, &[overran(), overran(), overran(), overran()]);

    assert_eq!((took, calls, pauses), (Err("overran 3".to_owned()), 3, 2));
}

#[test]
fn settling_waits_at_least_the_settle_time() {
    let start = std::time::Instant::now();

    settle(SETTLE);

    assert!(start.elapsed() >= SETTLE);
}

#[test]
fn each_pause_after_an_overrun_is_twice_the_one_before() {
    let mut pauses = Vec::new();

    let took = retried(ATTEMPTS, |p| pauses.push(p.as_millis()), overran);

    assert_eq!(took, Err("overran".to_owned()));
    assert_eq!(pauses, [300, 600, 1200, 2400, 4800]);
}

#[test]
fn a_sample_that_cannot_be_taken_is_not_taken_again() {
    let failed = Err(Attempt::Failed("no fixture".to_owned()));

    assert_eq!(retry(4, &[failed]), (Err("no fixture".to_owned()), 1, 0));
}

#[test]
fn a_sample_that_gives_a_time_is_taken_once() {
    let ok = Ok(Duration::from_millis(3));

    assert_eq!(retry(4, &[ok]), (Ok(Duration::from_millis(3)), 1, 0));
}

#[test]
fn time_program_fed_hands_the_program_its_input() {
    let (program, args) = quiet();

    let took = time_program_fed(&program, &args, &[], b"input\n".to_vec(), DEADLINE).unwrap();

    assert!(took > Duration::ZERO);
}

#[test]
fn time_program_fed_reports_a_program_it_cannot_start() {
    let err = time_program_fed(
        Path::new("/no/such/program"),
        &[],
        &[],
        b"input".to_vec(),
        DEADLINE,
    )
    .unwrap_err();

    assert!(err.starts_with("start /no/such/program"), "{err}");
}

#[test]
fn a_search_fixture_that_cannot_be_prepared_names_the_benchmark() {
    let (program, _) = quiet();
    let failing = Benchmark {
        fixture: Fixture::Search {
            lines: 1,
            prepare: &["--no-such-flag"],
        },
        ..*SUITE.iter().find(|b| b.name == "search_events").unwrap()
    };

    let err = time_benchmark(&program, &failing, DEADLINE, &Shared::default()).unwrap_err();

    assert!(
        err.starts_with("prepare the fixture of search_events: "),
        "{err}"
    );
}

/// A shell script under `dir` standing in for the core: `body` runs
/// whatever it is started with.
#[cfg(unix)]
pub(super) fn stand_in(dir: &Path, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let core = dir.join("parinn");
    std::fs::write(&core, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&core, std::fs::Permissions::from_mode(0o755)).unwrap();
    core
}

/// The benchmark of the `UserPromptSubmit` handler over many runs, over
/// 2 runs of 1 line.
#[cfg(unix)]
fn small_recorded() -> Benchmark {
    Benchmark {
        fixture: Fixture::RecordedRuns {
            hook: "UserPromptSubmit",
            runs: 2,
            lines: 1,
        },
        ..*SUITE
            .iter()
            .find(|b| b.name == "hook_user_prompt_submit_many_runs")
            .unwrap()
    }
}

#[cfg(unix)]
#[test]
fn a_hook_over_many_runs_starts_on_a_copy_of_one_home_that_recorded_them() {
    let dir = testkit::TempDir::new().unwrap();
    // The hook exits 0 only over a home as the ingest left it, and
    // marks its own copy.
    let core = stand_in(
        dir.path(),
        &format!(
            r#"case "$1" in
ingest) mkdir "$PARINN_HOME"
   ls "$HOME"/.claude/projects/*/ | wc -l >> '{0}/ingests'; : > "$PARINN_HOME/recorded" ;;
hook) test -f "$PARINN_HOME/recorded" && test ! -f "$PARINN_HOME/hooked" || exit 1
   : > "$PARINN_HOME/hooked" ;;
esac"#,
            dir.path().display()
        ),
    );
    let shared = Shared::default();

    for _ in 0..2 {
        time_benchmark(&core, &small_recorded(), DEADLINE, &shared).unwrap();
    }

    let ingests = std::fs::read_to_string(dir.path().join("ingests")).unwrap();
    assert_eq!(ingests.trim(), "2", "one ingest, of 2 transcripts");
}

#[cfg(unix)]
#[test]
fn runs_that_cannot_be_recorded_fail_naming_the_benchmark() {
    let dir = testkit::TempDir::new().unwrap();
    let core = stand_in(dir.path(), "exit 3");

    let err = time_benchmark(&core, &small_recorded(), DEADLINE, &Shared::default()).unwrap_err();

    assert!(
        err.starts_with("prepare the fixture of hook_user_prompt_submit_many_runs: "),
        "{err}"
    );
}

/// A core's stand-in that plans as the core does, `result-receipt
/// plan` printing the command of its one check, and exits 0 for
/// anything else; `hook` and `mcp` with `status`.
#[cfg(unix)]
fn planning(dir: &Path, status: u8) -> std::path::PathBuf {
    stand_in(
        dir,
        &format!(
            r#"case "$1" in
result-receipt) printf '{{"checks":[{{"command":"run --checks %s fmt"}}]}}' "$4" ;;
hook|mcp) exit {status} ;;
esac"#
        ),
    )
}

/// A planned check's benchmark over a small generated clone.
fn small_planned(hook: &'static str) -> Benchmark {
    Benchmark {
        fixture: Fixture::PlannedCheck {
            hook,
            files: 3,
            bytes: 300,
        },
        ..*SUITE
            .iter()
            .find(|b| b.name == "hook_pre_tool_use_planned_check")
            .unwrap()
    }
}

#[cfg(unix)]
#[test]
fn a_planned_checks_call_is_timed_over_a_clone_its_samples_share() {
    let dir = testkit::TempDir::new().unwrap();
    let core = planning(dir.path(), 0);
    let shared = Shared::default();

    for hook in ["PreToolUse", "PostToolUse"] {
        let took = time_benchmark(&core, &small_planned(hook), DEADLINE, &shared).unwrap();
        assert!(took > Duration::ZERO, "{hook}");
    }

    let planned = shared.planned(&core, 3, 300).unwrap();
    assert!(Rc::ptr_eq(
        &planned,
        &shared.planned(&core, 3, 300).unwrap()
    ));
    assert_eq!(planned.command, "run --checks .parinn/checks fmt");
    assert!(
        planned.worktree.root().join(".git/HEAD").exists(),
        "committed with git"
    );
    let other = shared.planned(&core, 2, 300).unwrap();
    assert_ne!(other.worktree.root(), planned.worktree.root());
    let root = planned.worktree.root().to_path_buf();
    drop((planned, other, shared));
    assert!(!root.exists(), "removed with what the run shared");
}

#[cfg(unix)]
#[test]
fn a_clone_is_planned_under_a_home_of_its_own_never_the_machine_s() {
    let dir = testkit::TempDir::new().unwrap();
    let seen = dir.path().join("seen");
    let core = stand_in(
        dir.path(),
        &format!(
            r#"printf '%s\n%s' "$HOME" "$PARINN_HOME" > '{}'
printf '{{"checks":[{{"command":"run --checks %s fmt"}}]}}' "$4""#,
            seen.display()
        ),
    );
    let shared = Shared::default();

    let planned = shared.planned(&core, 3, 300).unwrap();

    let root = planned.worktree.root();
    let homes = std::fs::read_to_string(&seen).unwrap();
    assert_eq!(
        homes,
        format!(
            "{}\n{}",
            root.display(),
            root.join(".git/parinn-home").display()
        ),
        "ENG-14: outside the worktree a match reads"
    );
}

#[cfg(unix)]
#[test]
fn a_planned_check_that_cannot_be_prepared_or_bound_says_why() {
    let dir = testkit::TempDir::new().unwrap();
    let (quiet_dir, failing_dir) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::create_dir_all(&quiet_dir).unwrap();
    std::fs::create_dir_all(&failing_dir).unwrap();
    let silent = stand_in(&quiet_dir, "exit 0");
    let unbound = planning(&failing_dir, 3);
    let shared = Shared::default();
    let too_small = Benchmark {
        fixture: Fixture::PlannedCheck {
            hook: "PreToolUse",
            files: 0,
            bytes: 1,
        },
        ..small_planned("PreToolUse")
    };

    let no_command = time_benchmark(&silent, &small_planned("PreToolUse"), DEADLINE, &shared);
    let no_room = time_benchmark(&silent, &too_small, DEADLINE, &shared);
    let not_bound = time_benchmark(&unbound, &small_planned("PreToolUse"), DEADLINE, &shared);

    let no_command = no_command.unwrap_err();
    assert!(
        no_command.ends_with("result-receipt plan gave no command"),
        "{no_command}"
    );
    assert_eq!(
        no_room.unwrap_err(),
        "generate a worktree: no room for the list of checks"
    );
    let not_bound = not_bound.unwrap_err();
    assert!(
        not_bound.starts_with("hook_pre_tool_use_planned_check: bind the run to its worktree: "),
        "{not_bound}"
    );
}

#[test]
fn output_of_gives_what_a_program_printed_and_fails_as_time_program_does() {
    let (program, _) = quiet();

    let printed = output_of(&program, &["--list"], &[], DEADLINE).unwrap();

    assert!(
        printed.contains("output_of_gives_what_a_program_printed"),
        "{printed}"
    );
    let err = output_of(&program, &["--no-such-flag"], &[], DEADLINE).unwrap_err();
    assert!(err.contains(" --no-such-flag exited "), "{err}");
}

#[cfg(unix)]
#[test]
fn time_program_answering_gives_what_a_program_printed_on_its_input() {
    let dir = testkit::TempDir::new().unwrap();
    let echo = stand_in(dir.path(), "cat; echo; echo 'done'; exit \"$1\"");

    let (took, printed) =
        time_program_answering(&echo, &["0"], &[], b"in".to_vec(), DEADLINE).unwrap();
    let err = time_program_answering(&echo, &["3"], &[], Vec::new(), DEADLINE).unwrap_err();

    assert!(took > Duration::ZERO);
    assert_eq!(printed, "in\ndone\n");
    assert!(err.contains(" 3 exited "), "{err}");
    assert!(err.ends_with(": done"), "{err}");
}

#[test]
fn last_line_is_the_last_that_is_not_blank() {
    assert_eq!(last_line("a\n b \n \n"), Some("b"));
    assert_eq!(last_line("\n"), None);
}

#[test]
fn a_planned_checks_sample_that_left_its_match_unknown_is_taken_again() {
    let base = testkit::TempDir::new().unwrap();
    let home = fixture::Home::with_transcript(base.path(), "x\n").unwrap();
    assert_eq!(matched(&home, "b"), Ok(()));

    let audit = home.env()[1].1.join("audit");
    std::fs::create_dir_all(&audit).unwrap();
    std::fs::write(
        audit.join("audit-000001.jsonl"),
        r#"{"counter":"worktree_match_unknown"}"#,
    )
    .unwrap();

    let found = matched(&home, "b");
    if cfg!(target_os = "linux") {
        assert_eq!(
            found,
            Err(Attempt::Overran(
                "b: the handler counted worktree_match_unknown: no worktree match was timed"
                    .to_owned()
            ))
        );
    } else {
        assert_eq!(found, Ok(()));
    }
}
