//! Finding a tool call's run while lines of a transcript are still to be
//! read (PRV-14, I2).

use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;

use mcp::tool_call::Runs;
use serde_json::json;

use super::super::tests::{Fixture, HARNESS, SESSION};
use super::super::{Running, is_complete};
use super::*;

const CALL: &str = "toolu_both";

#[test]
fn a_finder_returns_the_runs_read_or_none_once_its_wait_passes() {
    let shared = Arc::new(Shared::default());
    shared.read("toolu_1".to_owned(), "s".to_owned());
    shared.read("toolu_1".to_owned(), "s".to_owned());
    let finder = Finder(shared.clone());

    assert!(!finder.serving());
    assert_eq!(finder.find("toolu_1", Duration::from_secs(5)).0, ["s"]);
    let (none, waited) = finder.find("toolu_2", Duration::from_millis(30));
    assert!(none.is_empty());
    assert!(waited >= Duration::from_millis(30));
    shared.stop();
    assert!(shared.stopping());
}

fn calling(id: &str) -> String {
    format!(
        "{}\n",
        json!({"type": "assistant", "sessionId": SESSION, "uuid": "u-call",
            "message": {"content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {}}]}})
    )
}

/// A served harness session whose main run's line carries [`CALL`], read,
/// and its subagent's transcript, empty.
fn read_in_main() -> (Fixture, Running, PathBuf) {
    let f = Fixture::new();
    let subagent = f.subagent("explore");
    std::fs::write(&subagent, "").unwrap();
    std::fs::write(f.main(), calling(CALL)).unwrap();
    f.bind(SESSION, &f.main(), HARNESS);
    let mut running = f.running(Some(HARNESS), None);
    running.look();

    (f, running, subagent)
}

#[test]
fn a_second_run_s_line_not_read_yet_is_read_before_the_call_s_run_is_told() {
    let (f, mut running, subagent) = read_in_main();
    std::fs::write(&subagent, calling(CALL)).unwrap();
    let finder = Finder(f.shared.clone());

    let (told, call) = std::sync::mpsc::channel();
    std::thread::spawn(move || told.send(finder.find(CALL, Duration::from_secs(60)).0));
    let runs = loop {
        running.look();
        match call.try_recv() {
            Err(TryRecvError::Empty) => {}
            runs => break runs.unwrap(),
        }
    };

    assert_eq!(runs, [SESSION.to_owned(), format!("{SESSION}/explore")]);
}

#[test]
fn a_call_waits_for_no_read_while_every_line_written_is_read() {
    let (f, _running, _) = read_in_main();

    let (runs, waited) = Finder(f.shared.clone()).find(CALL, Duration::from_secs(60));

    assert_eq!(runs, [SESSION]);
    assert!(waited < Duration::from_secs(30), "{waited:?}");
}

#[test]
fn a_read_that_never_comes_holds_a_call_back_no_longer_than_its_bound() {
    let (f, _running, subagent) = read_in_main();
    std::fs::write(&subagent, calling(CALL)).unwrap();
    let bound = Duration::from_millis(30);

    let (runs, waited) = Finder(f.shared.clone()).find(CALL, bound);

    assert_eq!(runs, [SESSION]);
    assert!(waited >= bound, "{waited:?}");
}

#[test]
fn a_pass_cut_short_answers_no_call_and_the_next_whole_one_does() {
    let (f, mut running, subagent) = read_in_main();
    std::fs::write(&subagent, calling(CALL)).unwrap();
    let passes = &f.shared.passes;
    let asked = passes.ask();

    running.read_pass(&|| true);
    assert!(passes.complete_to() <= asked && passes.unread());
    running.read_pass(&|| false);

    assert!(passes.complete_to() > asked && !passes.unread());
}

#[test]
fn a_transcript_whose_scan_fails_for_the_first_time_leaves_a_pass_incomplete() {
    let (none, one) = (
        BTreeSet::new(),
        BTreeSet::from([PathBuf::from("/t/a.jsonl")]),
    );

    assert!(is_complete(true, &none, &none));
    assert!(!is_complete(false, &none, &none), "a transcript not read");
    assert!(!is_complete(true, &none, &one));
    assert!(is_complete(true, &one, &one), "its second failure");
    assert!(is_complete(true, &one, &none), "it scans again");
}

#[test]
fn a_harness_session_just_bound_is_unread_before_a_pass_reads_it() {
    let (f, mut running, _) = read_in_main();
    let next = f.projects().join("next.jsonl");
    std::fs::write(&next, calling(CALL)).unwrap();
    f.bind("next", &next, HARNESS);
    assert!(!f.shared.passes.unread());

    running.bind();

    assert!(f.shared.passes.unread());
}

#[test]
fn a_waiting_call_is_told_by_a_pass_begun_after_it_asked_and_no_earlier_one() {
    let (f, _running, subagent) = read_in_main();
    let (finder, passes) = (Finder(f.shared.clone()), &f.shared.passes);
    let mut waiting = None;
    let before = passes.begin();
    std::fs::write(&subagent, calling(CALL)).unwrap();

    assert!(!finder.told(CALL, &mut waiting));
    assert!(
        !finder.told(CALL, &mut waiting),
        "no pass is complete since"
    );
    passes.complete(before);
    assert!(!finder.told(CALL, &mut waiting), "it began before the line");
    passes.complete(passes.begin());

    assert!(finder.told(CALL, &mut waiting));
}
