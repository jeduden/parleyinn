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
    let command = world.command("", &["--timeout", "1"], &["sleep", "60"]);
    let report = world.run(command);

    assert_eq!(report.status, Some(124), "{report:?}");
    assert_eq!(report.reasons(), ["timed-out"]);
}

#[test]
fn a_check_that_leaves_a_process_behind_is_stopped() {
    let world = World::new();
    let report = shell(&world, "sleep 60 >/dev/null 2>&1 &");

    assert_eq!(report.status, Some(0), "{report:?}");
    assert_eq!(report.reasons(), ["process-left-behind"]);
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
    let mut command = world.command("", &[], &["true"]);
    command.env("CARGO_TARGET_DIR", world.path("shared-target"));
    let report = world.run(command);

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
    let world = World::new();
    let check = ["sh", "-c", "test \"$ASKED\" = yes && test -z \"$OTHER\""];
    let mut command = world.command("", &["--env", "ASKED"], &check);
    command.env("ASKED", "yes").env("OTHER", "no");
    let report = world.run(command);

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
    let mut command = world.command("", &[], &["/bin/true"]);
    let path = std::env::var("PATH").unwrap();
    command.env("PATH", format!("{folder}:{path}"));
    let report = world.run(command);

    assert_eq!(report.status, Some(125), "{}", report.stderr);
    assert!(
        report.stderr.contains("strace did not run the check"),
        "{}",
        report.stderr
    );
    assert!(report.report.is_null());
}

#[test]
fn an_error_is_printed_with_its_cause() {
    let world = World::new();
    let report = world.run(world.command("", &["--checkout", "/nonexistent"], &["true"]));

    assert_eq!(report.status, Some(125), "{}", report.stderr);
    assert!(
        report.stderr.contains("cannot open the checkout"),
        "{}",
        report.stderr
    );
    assert!(report.stderr.contains("No such file"), "{}", report.stderr);
}

#[test]
fn a_start_folder_that_is_gone_is_an_error() {
    let world = World::new();
    let gone = world.path("gone");
    let script = format!("mkdir '{gone}' && cd '{gone}' && rmdir '{gone}' && exec \"$0\"");
    let output = std::process::Command::new("sh")
        .args(["-c", &script, env!("CARGO_BIN_EXE_watch-program")])
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(125));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("cannot read the working directory"),
        "{stderr}"
    );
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
    let mut command = world.command("", &[], &["cat", "built/lib"]);
    command.env("CARGO_TARGET_DIR", "built");
    let report = world.run(command);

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
