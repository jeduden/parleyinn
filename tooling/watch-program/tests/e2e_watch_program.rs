//! The built executable as a process (ENG-48): what it is handed, what
//! it prints and the status it ends with.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

mod support;

use std::path::Path;
use std::process::{Command, Output};

use support::World;

/// Runs `script` in a shell that names the built executable `$0`, with
/// `arguments` after it, in this world's home.
fn through_a_shell(world: &World, script: &str, arguments: &[String]) -> Output {
    // A hung watch program fails the test, it does not stall it.
    let mut command = Command::new("timeout");
    command
        .args([
            "60",
            "bash",
            "-c",
            script,
            env!("CARGO_BIN_EXE_watch-program"),
        ])
        .args(arguments);
    testkit::isolate(&mut command, Path::new(&world.path("home")));
    command.current_dir(world.checkout());
    command.env_remove("CARGO_TARGET_DIR");
    command.env("TMPDIR", world.path("tmp"));
    command.output().unwrap()
}

/// Closes every descriptor the test runner handed down. A CI runner
/// hands down ones far above 9.
const CLOSE: &str = "for f in /proc/$$/fd/*; do n=${f##*/}; \
[ \"$n\" -gt 2 ] && eval \"exec $n>&-\"; done\n";

#[test]
fn case_10_a_file_handed_over_already_open_is_refused() {
    let world = World::new();
    let script = format!("{CLOSE}exec \"$0\" \"$@\" 3<data/inherit.txt");
    let check = ["sh", "-c", "read line <&3; test \"$line\" = inherit"];
    let output = through_a_shell(&world, &script, &world.args(&[], &check));
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let report = world.watched(output.status.code(), stderr);

    assert_eq!(report.reasons(), ["handed-open-file"], "{report:?}");
    assert!(!report.complete(), "{report:?}");
    assert!(
        report.stderr.contains("pass not stored, handed-open-file"),
        "{report:?}"
    );
}

#[test]
fn an_error_is_printed_with_its_cause() {
    let world = World::new();
    let arguments = world.args(&["--checkout", "/nonexistent"], &["true"]);
    let output = through_a_shell(&world, "exec \"$0\" \"$@\"", &arguments);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(125), "{stderr}");
    assert!(stderr.contains("cannot open the checkout"), "{stderr}");
    assert!(stderr.contains("No such file"), "{stderr}");
}

#[test]
fn a_start_folder_that_is_gone_is_an_error() {
    let world = World::new();
    let gone = world.path("gone");
    let script = format!("mkdir '{gone}' && cd '{gone}' && rmdir '{gone}' && exec \"$0\"");
    let output = through_a_shell(&world, &script, &[]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(125), "{stderr}");
    assert!(
        stderr.contains("cannot read the working directory"),
        "{stderr}"
    );
}

#[test]
fn a_check_that_passes_ends_with_status_0() {
    let world = World::new();
    let script = format!("{CLOSE}exec \"$0\" \"$@\"");
    let output = through_a_shell(&world, &script, &world.args(&[], &["true"]));
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert_eq!(stderr, "");
}

#[test]
fn a_wrong_command_line_ends_with_status_2() {
    let world = World::new();
    let output = through_a_shell(&world, "exec \"$0\"", &[]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("usage: watch-program"), "{stderr}");
}
