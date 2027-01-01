//! Finding a tool call's run while lines of a transcript are still to be
//! read (PRV-14, I2).

use std::sync::mpsc::TryRecvError;

use super::*;

const CALL: &str = "toolu_both";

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
    assert!(!passes.read_since(asked) && passes.unread());
    running.read_pass(&|| false);

    assert!(passes.read_since(asked) && !passes.unread());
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
