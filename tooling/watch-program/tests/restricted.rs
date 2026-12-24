//! Restricted checks (ENG-48): a check that can read and start only the
//! files of the input list of an earlier watched run of it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

mod support;

use std::fs;

use serde_json::Value;
use support::{Watched, World};

/// Watches `script`, keeps its file-access report to restrict to and removes it.
fn listed(world: &World, script: &str) -> Value {
    let watched = world.watch(&["sh", "-c", script]);
    assert_eq!(watched.status, Some(0), "{watched:?}");
    fs::write(world.path("earlier.json"), watched.report.to_string()).unwrap();
    fs::remove_file(world.path("report.json")).unwrap();
    watched.report
}

/// Leaves the opened file `name` out of the `watched` report to restrict to.
fn leave_out(world: &World, watched: &Value, name: &str) {
    let mut short = watched.clone();
    short["opened"].as_object_mut().unwrap().remove(name);
    fs::write(world.path("earlier.json"), short.to_string()).unwrap();
}

fn restricted(world: &World, script: &str) -> Watched {
    let earlier = world.path("earlier.json");
    world.run(&["--restrict-to", &earlier], &["sh", "-c", script], &[])
}

const BOTH: &str = "cat data/open.txt data/raw.txt >/dev/null";

#[test]
fn a_check_passes_restricted_to_what_it_opened() {
    let world = World::new();
    listed(&world, BOTH);

    let report = restricted(&world, BOTH);

    assert_eq!(report.status, Some(0), "{report:?}");
    assert_eq!(report.reasons(), Vec::<String>::new(), "{report:?}");
    assert!(report.complete());
    assert!(report.report.get("opened").is_none(), "{report:?}");
}

#[test]
fn an_unlisted_file_is_refused() {
    let world = World::new();
    listed(&world, BOTH);

    let report = restricted(&world, "cat data/statx.txt >/dev/null");

    assert_eq!(report.status, Some(1), "{report:?}");
    assert_eq!(report.reasons(), ["failed"]);
}

#[test]
fn leaving_out_any_file_of_the_checkout_fails_the_check() {
    let world = World::new();
    let watched = listed(&world, BOTH);
    let checkout = world.checkout().display().to_string();
    let opened = watched["opened"].as_object().unwrap();
    let inside: Vec<&String> = opened.keys().filter(|p| p.starts_with(&checkout)).collect();
    assert_eq!(inside.len(), 2, "{inside:?}");

    for left_out in inside {
        leave_out(&world, &watched, left_out);

        let report = restricted(&world, BOTH);

        assert_eq!(report.status, Some(1), "{left_out}: {report:?}");
    }
}

#[test]
fn a_file_read_only_through_proc_is_refused() {
    let world = World::new();
    let file = world.checkout().join("data/open.txt").display().to_string();
    // Both lead the check there. The watch program runs in this process,
    // outside the checkout, so only the second leads it there too.
    let names = [
        "/proc/self/cwd/data/open.txt".to_owned(),
        format!("/proc/self/root{file}"),
    ];
    for name in names {
        let script = format!("cat '{name}' >/dev/null");
        let watched = listed(&world, &script);
        leave_out(&world, &watched, &file);

        let report = restricted(&world, &script);

        assert_eq!(report.status, Some(1), "{name}: {report:?}");
        assert_eq!(report.reasons(), ["failed"], "{name}");
    }
}

#[test]
fn a_program_the_input_list_does_not_name_does_not_start() {
    let world = World::new();
    listed(&world, ":");
    let script = world.executable("data/tool.sh", "#!/bin/sh\n");

    let earlier = world.path("earlier.json");
    let report = world.run(&["--restrict-to", &earlier], &[&script], &[]);

    assert_eq!(report.status, Some(126), "{report:?}");
    assert_eq!(report.reasons(), ["failed"]);
}

#[test]
fn a_program_the_watched_run_made_does_not_start() {
    let world = World::new();
    world.executable("data/tool.sh", "#!/bin/sh\n");
    let watched = listed(&world, "cp data/tool.sh data/made.sh && data/made.sh");
    let made = world.checkout().join("data/made.sh").display().to_string();
    let made = &watched["programs"][made];
    assert!(made.is_object() && made["sha256"].is_null(), "{watched}");

    let report = restricted(&world, "data/made.sh");

    assert_eq!(report.status, Some(126), "{report:?}");
    assert_eq!(report.reasons(), ["failed"]);
}

#[test]
fn a_check_has_a_temporary_folder_of_its_own() {
    let world = World::new();
    let script = "echo \"$TMPDIR\" > data/own \
                  && echo a > \"$TMPDIR/a\" && mkdir \"$TMPDIR/d\" && mv \"$TMPDIR/a\" \"$TMPDIR/d/a\" \
                  && cat \"$TMPDIR/d/a\" >/dev/null && rm -r \"$TMPDIR/d\"";
    listed(&world, script);

    let report = restricted(&world, script);

    assert_eq!(report.status, Some(0), "{report:?}");
    let own = fs::read_to_string(world.checkout().join("data/own")).unwrap();
    let own = own.trim_end();
    assert_ne!(own, world.path("tmp"), "the caller's folder is not its own");
    assert!(!fs::exists(own).unwrap(), "{own} is still there");
    let left: Vec<_> = fs::read_dir(world.path("tmp"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .filter(|n| n.to_string_lossy().starts_with("watch-program-"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_check_in_a_checkout_with_an_earlier_build_is_not_stored() {
    let world = World::new();
    listed(&world, BOTH);
    fs::create_dir(world.checkout().join("target")).unwrap();
    world.write("target/built", "b");

    let report = restricted(&world, BOTH);

    assert_eq!(report.status, Some(0), "{report:?}");
    assert_eq!(report.reasons(), ["earlier-build"]);
}

#[test]
fn a_check_that_changes_a_file_of_its_input_list_is_not_stored() {
    let world = World::new();
    listed(&world, BOTH);

    // The lock refuses no write, so the check itself passes.
    let report = restricted(&world, "echo more >> data/open.txt");

    assert_eq!(report.status, Some(0), "{report:?}");
    assert_eq!(report.reasons(), ["input-changed"]);
}

#[test]
fn a_process_left_behind_is_stopped_and_not_stored() {
    let world = World::new();
    // An input list that can start `sleep`.
    listed(&world, "sleep 0");

    leaves_behind(&world, "sleep 60");
}

/// Names itself with a byte that is not UTF-8. Given an argument, it then
/// waits, for a minute at most.
const NAMES_ITSELF: &str = r#"
#include <sys/prctl.h>
#include <unistd.h>
int main(int c,char**v){
  prctl(PR_SET_NAME,"\377");
  if(c>1){alarm(60);pause();}
  return 0;}
"#;

#[test]
fn a_process_left_behind_whose_name_is_not_text_is_stopped_too() {
    let world = World::new();
    let program = world.probe(NAMES_ITSELF, &[]);
    listed(&world, &program);

    leaves_behind(&world, &format!("{program} stay"));
}

/// Runs `start` restricted, in the background of a check that ends
/// before it, and asserts that it is stopped and no pass is stored.
fn leaves_behind(world: &World, start: &str) {
    let script = format!("{start} >/dev/null 2>&1 & echo $! > data/pid; exit 0");

    let report = restricted(world, &script);

    assert_eq!(report.status, Some(0), "{report:?}");
    assert_eq!(report.reasons(), ["process-left-behind"]);
    let pid = fs::read_to_string(world.checkout().join("data/pid")).unwrap();
    assert!(ended(pid.trim()), "{pid} still runs");
}

/// Whether the process `pid` ends within a few seconds: the kill that
/// stopped it is not waited for.
fn ended(pid: &str) -> bool {
    (0..300).any(|_| {
        let stat = fs::read(format!("/proc/{pid}/stat")).unwrap_or_default();
        let gone = stat.is_empty() || String::from_utf8_lossy(&stat).contains(") Z ");
        if !gone {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        gone
    })
}

#[test]
fn a_restricted_check_past_its_time_is_stopped() {
    let world = World::new();
    listed(&world, "sleep 0");
    let earlier = world.path("earlier.json");

    let options = ["--restrict-to", &earlier, "--timeout", "1"];
    let report = world.run(&options, &["sh", "-c", "sleep 60"], &[]);

    assert_eq!(report.status, Some(124), "{report:?}");
    assert_eq!(report.reasons(), ["timed-out"]);
}

#[test]
fn a_report_that_cannot_be_read_runs_nothing() {
    let world = World::new();

    let report = restricted(&world, "echo ran > data/ran");

    assert_eq!(report.status, Some(125), "{report:?}");
    assert!(
        report.stderr.contains("cannot read the file-access report"),
        "{report:?}"
    );
    assert!(!world.checkout().join("data/ran").exists());
}
