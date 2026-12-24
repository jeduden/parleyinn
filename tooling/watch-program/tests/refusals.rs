//! What else leaves a pass unstored (ENG-48), and what the watch
//! program leaves of the check itself: its status and its output.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

mod support;

use support::World;

fn shell(world: &World, script: &str) -> support::Watched {
    world.watch(&["sh", "-c", script])
}

/// Whether the process `pid` ends soon; one not yet reaped has ended.
fn gone(pid: &str) -> bool {
    (0..200).any(|_| {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"));
        let ended = stat.is_ok_and(|s| s.contains(") Z "));
        let ended = ended || !std::path::Path::new(&format!("/proc/{pid}")).exists();
        if !ended {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        ended
    })
}

#[test]
fn a_clean_pass_has_no_reason_and_names_the_path_search() {
    let world = World::new();
    let report = shell(&world, "cat data/open.txt >/dev/null");

    assert_eq!(report.reasons(), Vec::<String>::new(), "{report:?}");
    assert!(report.complete());
    assert_eq!(report.status, Some(0));
    assert!(report.opened("data/open.txt"));
    assert!(report.stderr.is_empty(), "{}", report.stderr);
}

#[test]
fn a_failed_check_keeps_its_status_and_is_not_stored() {
    let world = World::new();
    let report = shell(&world, "exit 3");

    assert_eq!(report.status, Some(3));
    assert_eq!(report.reasons(), ["failed"]);
    assert!(
        report.stderr.contains("pass not stored, failed"),
        "{}",
        report.stderr
    );
}

#[test]
fn a_killed_check_is_not_stored() {
    let world = World::new();
    let report = shell(&world, "kill -9 $$");

    assert_eq!(report.status, Some(137));
    assert_eq!(report.reasons(), ["killed"]);
}

#[test]
fn a_check_past_its_time_is_stopped() {
    let world = World::new();
    let report = world.run(&["--timeout", "1"], &["sleep", "60"], &[]);

    assert_eq!(report.status, Some(124), "{report:?}");
    assert_eq!(report.reasons(), ["timed-out"]);
}

#[test]
fn a_check_that_leaves_a_process_behind_is_stopped() {
    let world = World::new();
    let report = shell(&world, "sleep 60 >/dev/null 2>&1 & echo $! > data/pid");

    assert_eq!(report.status, Some(0), "{report:?}");
    assert_eq!(report.reasons(), ["process-left-behind"]);
    let pid = std::fs::read_to_string(world.checkout().join("data/pid")).unwrap();
    assert!(gone(pid.trim()), "{pid} still runs");
}

#[test]
fn an_input_the_check_rewrites_is_not_stored() {
    let world = World::new();
    let report = shell(&world, "cat data/open.txt; echo more >> data/open.txt");

    assert_eq!(report.reasons(), ["input-changed"], "{report:?}");
}

#[test]
fn a_file_the_check_writes_and_reads_is_no_input() {
    let world = World::new();
    let report = shell(&world, "mkdir out; echo x > out/f; cat out/f; ls out");

    assert_eq!(report.reasons(), Vec::<String>::new(), "{report:?}");
    assert!(!report.opened("out/f"), "{report:?}");
    assert!(report.own_opened("out/f"), "{report:?}");
    // Making it only works where nothing had the name.
    assert_eq!(report.kind("out"), "absent", "{report:?}");
}

#[test]
fn a_read_of_another_checkout_is_not_stored() {
    let world = World::new();
    let other = world.path("other");
    std::fs::create_dir_all(format!("{other}/.git")).unwrap();
    std::fs::write(format!("{other}/f"), "x").unwrap();
    let report = shell(&world, &format!("cat '{other}/f'"));

    assert_eq!(report.reasons(), ["other-checkout"], "{report:?}");
}

#[test]
fn a_build_folder_outside_the_checkout_is_not_stored() {
    let world = World::new();
    let shared = world.path("shared-target");
    let report = world.run(&[], &["true"], &[("CARGO_TARGET_DIR", &shared)]);

    assert_eq!(report.reasons(), ["other-checkout"], "{report:?}");
}

#[test]
fn a_check_that_traces_is_not_stored() {
    let world = World::new();
    // The inner strace cannot attach under the outer one.
    let report = shell(&world, "strace -o /dev/null true; true");

    assert!(
        report.reasons().contains(&"traced-itself".to_owned()),
        "{report:?}"
    );
}

#[test]
fn only_the_variables_asked_for_reach_the_check() {
    assert!(
        std::env::var_os("CARGO_PKG_NAME").is_some(),
        "run it through cargo, or the check has nothing to inherit"
    );
    let world = World::new();
    // Neither of the last two may reach it: `OTHER` was not asked for,
    // and Cargo set the other one for this process.
    let script = "test \"$ASKED\" = yes && test -z \"$OTHER$CARGO_PKG_NAME\"";
    let check = ["sh", "-c", script];
    let report = world.run(
        &["--env", "ASKED"],
        &check,
        &[("ASKED", "yes"), ("OTHER", "no")],
    );

    assert_eq!(report.status, Some(0), "{report:?}");
    assert_eq!(report.report["environment"]["ASKED"], "yes");
}

#[test]
fn a_command_that_is_not_there_or_a_bad_line_writes_no_report() {
    let world = World::new();

    let report = world.watch(&["no-such-command"]);
    assert_eq!(report.status, Some(127), "{}", report.stderr);
    assert!(report.report.is_null());

    let report = world.watch(&[]);
    assert_eq!(report.status, Some(2), "{}", report.stderr);
    assert!(report.stderr.contains("usage:"), "{}", report.stderr);
}

#[test]
fn a_run_strace_cannot_watch_is_an_error_with_no_report() {
    let world = World::new();
    world.executable("data/strace", "#!/bin/sh\nexit 1\n");
    let folder = world.checkout().join("data").display().to_string();
    let path = std::env::var("PATH").unwrap();
    let path = format!("{folder}:{path}");
    let report = world.run(&[], &["/bin/true"], &[("PATH", &path)]);

    assert_eq!(report.status, Some(125), "{}", report.stderr);
    assert!(
        report.stderr.contains("strace did not run the check"),
        "{}",
        report.stderr
    );
    assert!(report.report.is_null());
}

/// A build folder as cargo marks one, left by an earlier run.
fn earlier_build(world: &World, folder: &str) {
    std::fs::create_dir_all(world.checkout().join(folder).join("debug")).unwrap();
    world.write(
        &format!("{folder}/CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55",
    );
    world.write(
        &format!("{folder}/debug/lib"),
        "compiled from sources this run never reads",
    );
    world.executable(&format!("{folder}/debug/tool"), "#!/bin/sh\n:\n");
}

#[test]
fn a_file_an_earlier_run_built_is_not_stored() {
    let world = World::new();
    earlier_build(&world, "target");
    let report = shell(&world, "cat target/debug/lib >/dev/null");

    assert_eq!(report.reasons(), ["earlier-build"], "{report:?}");
    assert!(!report.complete());
}

#[test]
fn a_program_an_earlier_run_built_is_not_stored() {
    let world = World::new();
    earlier_build(&world, "out");
    let report = world.watch(&["./out/debug/tool"]);

    assert_eq!(report.reasons(), ["earlier-build"], "{report:?}");
}

#[test]
fn a_file_in_the_named_build_folder_is_not_stored_without_a_tag() {
    let world = World::new();
    std::fs::create_dir_all(world.checkout().join("built")).unwrap();
    world.write("built/lib", "x");
    let report = world.run(&[], &["cat", "built/lib"], &[("CARGO_TARGET_DIR", "built")]);

    assert_eq!(report.reasons(), ["earlier-build"], "{report:?}");
}

#[test]
fn a_build_the_run_makes_itself_is_stored() {
    let world = World::new();
    let report = shell(
        &world,
        "mkdir target; echo 'Signature: x' > target/CACHEDIR.TAG; echo x > target/lib; cat target/lib",
    );

    assert_eq!(report.reasons(), Vec::<String>::new(), "{report:?}");
}
