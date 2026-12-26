//! Live ingest's record of run ends (LMK-01).

use administration::node::Node;
use administration::origin::DeviceKeys;

use super::super::run_ends::{AT_STOP, RunEnds, TRIED_AGAIN};
use super::*;
use crate::tests::{Process, log_with, logged_lines};

mod cut;

/// What live ingest keeps to record run ends, with deadlines that never
/// pass, however long a test's machine stalls.
pub(super) fn ends_without_deadline() -> RunEnds {
    let mut ends = RunEnds::default();
    ends.deadline = Box::new(|_| Box::new(|| false));
    ends
}

/// Starts deadlines that have each passed once asked more than `checks`
/// times.
fn passing_after(checks: usize) -> super::super::run_ends::Deadlines {
    Box::new(move |_| {
        let left = std::cell::Cell::new(checks);
        Box::new(move || left.replace(left.get().saturating_sub(1)) == 0)
    })
}

#[test]
fn run_ends_that_cannot_be_recorded_are_audited() {
    let f = Fixture::new();
    f.home.create().unwrap();
    let mut running = f.running(Some(HARNESS), None);

    // A home no node started in has no device seat to record them in.
    running.record_run_ends(TRIED_AGAIN, &|| false);

    assert_eq!(f.counted(), ["live_ingest_failed"]);
}

#[test]
fn a_store_that_does_not_open_leaves_run_ends_unrecorded_and_audited() {
    let f = Fixture::new();
    f.home.create().unwrap();
    std::fs::create_dir_all(f.home.store()).unwrap();
    let mut running = f.running(Some(HARNESS), None);

    running.record_run_ends(TRIED_AGAIN, &|| false);

    assert_eq!(f.counted(), ["live_ingest_failed"]);
}

/// A reply of the subagent `agent`, or of the main agent.
fn reply(agent: Option<&str>) -> Value {
    json!({"type": "assistant", "sessionId": SESSION, "agentId": agent,
        "message": {"content": []}})
}

/// Appends `line` to the transcript at `path`, as the harness does.
fn append(path: &Path, line: &Value) {
    let mut file = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .unwrap();
    writeln!(file, "{line}").unwrap();
}

/// Binds a harness session whose foreground subagent reported.
pub(super) fn bound_report(f: &Fixture) {
    let report = json!({"type": "user", "sessionId": SESSION,
        "toolUseResult": {"status": "completed", "agentId": "a"},
        "message": {"content": [{"type": "tool_result", "tool_use_id": "c"}]}});
    let subagent = json!({"type": "assistant", "sessionId": SESSION, "agentId": "a",
        "message": {"content": []}});
    let call = json!({"type": "assistant", "sessionId": SESSION,
        "message": {"content": [{"type": "tool_use", "id": "c", "name": "Agent"}]}});
    std::fs::write(f.main(), format!("{call}\n{report}\n")).unwrap();
    std::fs::write(f.subagent("a"), format!("{subagent}\n")).unwrap();
    let mut store = Store::open(&f.home.store()).unwrap();
    Node::open(&f.home, &mut store, &mut OsEntropy).unwrap();
    f.bind(SESSION, &f.main(), HARNESS);
}

/// The run ends the node's device seat holds.
pub(super) fn held(f: &Fixture) -> ingest::run_end::Recorded {
    let store = Store::open(&f.home.store()).unwrap();
    let node = Node::find(&f.home, &store).unwrap();
    let keys = DeviceKeys::load(&store, &node.device().public()).unwrap();
    ingest::run_end::recorded(&store, &keys, &|| false).unwrap()
}

/// The seq of the event that the one run end recorded names as its
/// run's last, and that of the last one its writer's log holds.
#[track_caller]
fn ended_at(f: &Fixture) -> (u64, u64) {
    let ends = held(f).ends;
    let [end] = ends.as_slice() else {
        panic!("not one run end: {ends:?}, {:?}", f.counted());
    };
    let store = Store::open(&f.home.store()).unwrap();
    let head = store.head(end.last.writer).unwrap().unwrap();

    (end.last.seq.get(), head.get())
}

#[test]
fn a_report_s_run_end_is_recorded_by_the_second_poll_that_finds_it() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();

    running.poll();
    assert_eq!(held(&f).ends, []);
    running.poll();

    assert_eq!(ended_at(&f), (1, 1));
}

#[test]
fn a_run_end_is_recorded_though_other_transcripts_gain_a_line_in_every_pass() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();

    for _ in 0..2 {
        append(&f.main(), &reply(None));
        append(&f.subagent("b"), &reply(Some("b")));
        running.poll();
    }

    assert_eq!(ended_at(&f), (1, 1));
}

#[test]
fn a_run_that_gains_a_line_in_the_second_pass_is_ended_at_it_by_the_third() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();

    append(&f.subagent("a"), &reply(Some("a")));
    running.poll();
    assert_eq!(held(&f).ends, []);
    running.poll();

    assert_eq!(ended_at(&f), (2, 2));
}

#[test]
fn a_run_is_not_ended_by_its_report_at_the_message_that_continues_it() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();

    // The message reaches the subagent's transcript a pass before the
    // tool result that says so reaches its parent's.
    let message = json!({"type": "user", "sessionId": SESSION, "agentId": "a",
        "message": {"content": "go on"}});
    append(&f.subagent("a"), &message);
    running.poll();
    let continued = json!({"type": "user", "sessionId": SESSION,
        "toolUseResult": {"resumedAgentId": "a"},
        "message": {"content": [{"type": "tool_result", "tool_use_id": "m"}]}});
    append(&f.main(), &continued);
    for _ in 0..3 {
        running.poll();
    }

    assert_eq!(held(&f).ends, []);
}

#[test]
fn a_run_end_waits_for_the_pass_after_one_that_could_not_read_its_last_line() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    let line = std::fs::read(f.subagent("a")).unwrap();
    std::fs::write(f.subagent("a"), [&line[..], UNREADABLE].concat()).unwrap();

    running.poll();
    assert_eq!(held(&f).ends, [], "its last line is not read yet");
    std::fs::write(f.subagent("a"), line.repeat(2)).unwrap();
    running.poll();
    running.poll();

    assert_eq!(ended_at(&f), (2, 2));
}

/// A complete line that no read takes, as it is not UTF-8.
const UNREADABLE: &[u8] = &[0xff, b'\n'];

#[test]
fn a_transcript_that_goes_on_failing_holds_run_ends_back_for_one_pass() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    std::fs::write(f.subagent("b"), UNREADABLE).unwrap();

    running.poll();
    assert_eq!(held(&f).ends, [], "the next pass may read it");
    running.poll();

    assert_eq!(ended_at(&f), (1, 1));
    assert_eq!(failures(&f), 2, "one for each read of it");
}

#[test]
fn a_transcript_that_fails_anew_holds_run_ends_back_again() {
    let f = Fixture::new();
    bound_report(&f);
    std::fs::write(f.subagent("b"), UNREADABLE).unwrap();
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    let line = format!("{}\n", reply(Some("b")));
    std::fs::write(f.subagent("b"), &line).unwrap();
    running.poll();

    std::fs::write(f.subagent("b"), [line.as_bytes(), UNREADABLE].concat()).unwrap();
    running.poll();
    assert_eq!(held(&f).ends, [], "it was read in between");
    running.poll();

    assert_eq!(ended_at(&f), (1, 1));
}

#[test]
fn a_transcript_s_first_failure_holds_run_ends_back_whatever_failed_before_it() {
    let line = format!("{}\n", reply(Some("b")));
    // The one that failed before goes on failing, or is read.
    for b in [UNREADABLE, line.as_bytes()] {
        let f = Fixture::new();
        bound_report(&f);
        std::fs::write(f.subagent("b"), UNREADABLE).unwrap();
        let mut running = f.running(Some(HARNESS), None);
        running.bind();
        running.poll();
        running.poll();

        std::fs::write(f.subagent("b"), b).unwrap();
        std::fs::write(f.subagent("d"), UNREADABLE).unwrap();
        running.poll();
        assert_eq!(held(&f).ends, [], "the next pass may read `d`'s");
        running.poll();

        assert_eq!(ended_at(&f), (1, 1));
    }
}

/// Live ingest of a harness session whose subagent `b` started the
/// subagent `a`, not yet bound. `a` writes its last line, and `b`'s
/// transcript its report then, once a read has passed `a`'s transcript
/// and before it comes to `b`'s.
fn reported_during_a_read(f: &Fixture) -> Running {
    let says = |agent: Option<&str>, content: Value| {
        json!({"type": "assistant", "sessionId": SESSION, "agentId": agent,
            "message": {"content": content}})
    };
    let calls = |id: &str| json!([{"type": "tool_use", "id": id, "name": "Agent"}]);
    let report = json!({"type": "user", "sessionId": SESSION, "agentId": "b",
        "toolUseResult": {"status": "completed", "agentId": "a"},
        "message": {"content": [{"type": "tool_result", "tool_use_id": "d"}]}});
    let last = says(Some("a"), json!([]));
    std::fs::write(f.main(), format!("{}\n", says(None, calls("c")))).unwrap();
    std::fs::write(
        f.subagent("b"),
        format!("{}\n", says(Some("b"), calls("d"))),
    )
    .unwrap();
    // Its second line does not parse, so the read of it is audited, which
    // asks the clock for the time.
    std::fs::write(f.subagent("a"), format!("{last}\nx\n")).unwrap();
    let mut store = Store::open(&f.home.store()).unwrap();
    Node::open(&f.home, &mut store, &mut OsEntropy).unwrap();
    f.bind(SESSION, &f.main(), HARNESS);

    let (a, b) = (f.subagent("a"), f.subagent("b"));
    let source = a.canonicalize().unwrap();
    let written = std::cell::Cell::new(false);
    let append = |path: &Path, line: &Value| {
        let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
        writeln!(file, "{line}").unwrap();
    };
    let mut running = f.running(Some(HARNESS), None);
    running.capture.clock = Box::new(move || {
        let read = store.source(&source.to_string_lossy()).unwrap().is_some();
        if read && !written.replace(true) {
            append(&a, &last);
            append(&b, &report);
        }
        1_760_000_000
    });

    running
}

#[test]
fn a_run_end_names_a_last_line_written_after_a_read_passed_its_transcript() {
    let f = Fixture::new();
    let mut running = reported_during_a_read(&f);
    running.bind();

    running.poll();
    running.poll();
    running.poll();

    assert_eq!(ended_at(&f), (3, 3));
}

#[test]
fn a_server_stopping_reads_the_lines_written_while_it_read() {
    let f = Fixture::new();

    reported_during_a_read(&f).stop();

    assert_eq!(ended_at(&f), (3, 3));
}

#[test]
fn a_server_stopping_records_run_ends_though_a_transcript_goes_on_failing() {
    let f = Fixture::new();
    bound_report(&f);
    std::fs::write(f.subagent("b"), UNREADABLE).unwrap();
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();

    running.stop();

    assert_eq!(ended_at(&f), (1, 1));
    assert_eq!(failures(&f), 3, "one for each read of it");
}

#[test]
fn a_poll_the_stop_cuts_short_forgets_no_transcript_that_goes_on_failing() {
    let f = Fixture::new();
    bound_report(&f);
    std::fs::write(f.subagent("b"), UNREADABLE).unwrap();
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    // The input closes between two polls, so one more poll runs.
    f.shared.stop();
    running.poll();

    running.stop();

    assert_eq!(ended_at(&f), (1, 1));
    assert_eq!(failures(&f), 3, "one for each read of it");
}

#[test]
fn a_transcript_that_first_fails_as_the_server_stops_leaves_run_ends_out_audited_once() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    // The run's last lines, which no pass of the stop reads.
    let line = std::fs::read(f.subagent("a")).unwrap();
    std::fs::write(f.subagent("a"), [&line[..], UNREADABLE].concat()).unwrap();

    running.stop();

    assert_eq!(held(&f).ends, [], "it would name too early a last event");
    let details = details(&f, "live_ingest_failed");
    assert_eq!(details.len(), 3, "one for each read of it, then one more");
    assert_eq!(details.iter().filter(|d| *d == AT_STOP).count(), 1);
}

#[test]
fn only_a_failure_the_next_read_may_mend_leaves_a_read_unfinished() {
    let f = Fixture::new();
    let mut running = f.running(Some(HARNESS), None);
    let path = f.main();
    let read = |kind: io::ErrorKind| IngestError::Read {
        path: f.main(),
        source: kind.into(),
    };
    let moved = store::StoreError::PositionMoved { source: 1 };

    for (e, mendable) in [
        (IngestError::Store(moved), true),
        (IngestError::NotUtf8(f.main()), true),
        (read(io::ErrorKind::PermissionDenied), true),
        (read(io::ErrorKind::NotFound), false),
        (read(io::ErrorKind::InvalidInput), false),
        (
            IngestError::Waits {
                name: SESSION.to_owned(),
            },
            false,
        ),
    ] {
        assert_eq!(running.failed(&path, &e), mendable, "{e:?}");
    }
}

#[test]
fn a_recorded_run_end_that_does_not_read_is_audited() {
    let f = Fixture::new();
    bound_report(&f);
    let mut store = Store::open(&f.home.store()).unwrap();
    let node = Node::find(&f.home, &store).unwrap();
    let unread = store::NewEvent {
        kind: record::event::EventKind::RunEnd,
        provenance: record::event::Provenance::Structural,
        content: json!({}),
        commitment_key: record::commitment::CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    store.append(node.device_writer(), &[unread]).unwrap();

    let mut running = f.running(Some(HARNESS), None);
    running.bind();

    running.poll();
    running.poll();

    let counted = f.counted();
    assert!(
        counted.contains(&"run_end_unread".to_owned()),
        "{counted:?}"
    );
}

#[test]
fn a_read_that_gains_nothing_records_no_run_end() {
    // A home no node started in: recording would fail, and be audited.
    let f = Fixture::new();
    f.home.create().unwrap();

    f.running(Some(HARNESS), None).poll();

    assert_eq!(f.counted(), Vec::<String>::new());
}

#[test]
fn a_server_stopping_binds_and_reads_before_it_records_run_ends() {
    let f = Fixture::new();
    bound_report(&f);

    f.running(Some(HARNESS), None).stop();

    assert_eq!(held(&f).ends.len(), 1, "{:?}", f.counted());
}

#[test]
fn a_harness_session_end_observed_with_no_new_line_ends_its_runs_at_stop() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    running.poll();
    let main = held(&f).ends[0].ended_by.unwrap().writer;
    let observed = store::NewEvent {
        kind: record::event::EventKind::HookObservation,
        provenance: record::event::Provenance::Structural,
        // The session binding's start observation has the first hook order.
        content: json!({"hook": "SessionEnd", "harness_session": SESSION, "hook_order": 2}),
        commitment_key: record::commitment::CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    let mut store = Store::open(&f.home.store()).unwrap();
    store.append(main, &[observed]).unwrap();

    running.stop();

    let causes: Vec<_> = held(&f).ends.iter().map(|e| e.cause.as_str()).collect();
    assert_eq!(causes, ["subagent_result", "harness_session_end"]);
}

#[test]
fn a_server_stopping_with_no_harness_session_bound_records_nothing() {
    // A home no node started in: recording would fail, and be audited.
    let f = Fixture::new();
    f.home.create().unwrap();

    f.running(Some(HARNESS), None).stop();

    assert_eq!(f.counted(), Vec::<String>::new());
}

#[test]
fn a_run_end_that_cannot_be_recorded_is_logged_as_the_error_with_its_cause() {
    let f = Fixture::new();
    f.home.create().unwrap();
    let mut running = f.running(Some(HARNESS), None);
    let p = Process::new();
    p.configure("");

    log_with(&p, None, || running.record_run_ends(TRIED_AGAIN, &|| false));

    let lines = logged_lines(&p);
    let error = lines
        .iter()
        .find(|l| l.to_string().contains("record run ends"))
        .map(ToString::to_string)
        .unwrap_or_default();
    assert!(error.contains("Admin(Key("), "{lines:?}");
}

#[test]
fn live_ingest_logs_where_the_mcp_server_that_starts_it_does() {
    let f = Fixture::new();
    bound_report(&f);
    let _store = refusing(&f);
    let running = f.running(Some(HARNESS), None);
    f.shared.stop();
    let p = Process::new();
    p.configure("");

    log_with(&p, None, || {
        crate::spawn_capture(running)
            .recv_timeout(Duration::from_secs(10))
            .unwrap();
    });

    assert_eq!(failures(&f), 1, "{:?}", f.counted());
    let lines = logged_lines(&p);
    assert!(
        lines.iter().any(|l| l["msg"] == "record run ends"),
        "{lines:?}"
    );
}

#[test]
fn a_later_read_neither_reopens_the_store_nor_finds_the_node_again() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    running.poll();
    // With its key gone, finding the node again would fail, and be
    // audited; with its file gone, opening the store again would make an
    // empty one.
    std::fs::remove_dir_all(f.home.keys()).unwrap();
    std::fs::remove_file(f.home.store()).unwrap();
    let before = f.counted();

    running.record_run_ends(TRIED_AGAIN, &|| false);

    assert_eq!(f.counted(), before);
    assert!(!f.home.store().exists());
}

#[test]
fn starting_looks_for_no_run_end_and_the_second_poll_records_the_one_found() {
    let f = Fixture::new();
    bound_report(&f);
    let capture = f.running(Some(HARNESS), None).capture;

    let mut running = capture.start_with(ends_without_deadline());

    running.poll();
    assert_eq!(held(&f).ends.len(), 0, "{:?}", f.counted());
    running.poll();
    assert_eq!(held(&f).ends.len(), 1, "{:?}", f.counted());
}

/// How many failures of live ingest were audited.
fn failures(f: &Fixture) -> usize {
    f.counted()
        .iter()
        .filter(|c| *c == "live_ingest_failed")
        .count()
}

/// A live ingest whose store refuses every run end, until dropped.
fn refusing(f: &Fixture) -> rusqlite::Connection {
    let store = rusqlite::Connection::open(f.home.store()).unwrap();
    store
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON events WHEN NEW.kind = 'run_end' \
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
    store
}

#[test]
fn a_failed_record_is_tried_again_though_no_read_gains_anything() {
    let f = Fixture::new();
    bound_report(&f);
    let store = refusing(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.ends.retry_after = std::time::Duration::ZERO;
    running.bind();
    running.poll();
    running.poll();
    assert_eq!(failures(&f), 1, "{:?}", f.counted());

    store.execute_batch("DROP TRIGGER refuse").unwrap();
    running.poll();

    assert_eq!(held(&f).ends.len(), 1, "{:?}", f.counted());
    running.poll();
    assert_eq!(failures(&f), 1, "{:?}", f.counted());
}

#[test]
fn a_failed_record_waits_before_it_is_tried_again() {
    let f = Fixture::new();
    bound_report(&f);
    let _store = refusing(&f);
    let mut running = f.running(Some(HARNESS), None);
    // Longer than any test runs, so no stall of the machine retries it.
    running.ends.retry_after = std::time::Duration::from_secs(365 * 24 * 60 * 60);
    running.bind();

    for _ in 0..4 {
        running.poll();
    }

    assert_eq!(failures(&f), 1, "{:?}", f.counted());
}

#[test]
fn a_run_end_a_stopping_server_could_not_record_is_not_said_to_be_tried_again() {
    let f = Fixture::new();
    bound_report(&f);
    let _store = refusing(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    running.poll();

    running.stop();

    let entries = Log::new(f.home.audit()).entries().unwrap();
    let details: Vec<_> = entries
        .iter()
        .filter(|e| e.counter.as_deref() == Some("live_ingest_failed"))
        .map(|e| e.detail.as_str())
        .collect();
    assert_eq!(details, [TRIED_AGAIN, AT_STOP]);
}

/// What the audit entries under `counter` say.
fn details(f: &Fixture, counter: &str) -> Vec<String> {
    let entries = Log::new(f.home.audit()).entries().unwrap();
    entries
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some(counter))
        .map(|e| e.detail)
        .collect()
}

#[test]
fn a_server_stopping_past_its_deadline_records_no_run_end_and_audits_that_once() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    running.ends.deadline = passing_after(0);
    let p = Process::new();
    p.configure("");

    log_with(&p, None, || running.stop());

    assert_eq!(held(&f).ends, []);
    assert_eq!(details(&f, "live_ingest_failed"), [AT_STOP]);
    assert!(f.markers().is_empty(), "cleared as it stopped");
    let lines = logged_lines(&p);
    let logged = |l: &Value| l["msg"].to_string().contains("no run end recorded");
    assert!(lines.iter().any(logged), "{lines:?}");
}

#[test]
fn a_server_whose_deadline_passes_as_it_stops_records_each_run_end_or_audits_once() {
    let mut failed = 0;
    for checks in 0..64 {
        let f = Fixture::new();
        bound_report(&f);
        let mut running = f.running(Some(HARNESS), None);
        running.ends.deadline = passing_after(checks);

        running.stop();

        assert!(f.markers().is_empty(), "cleared as it stopped");
        failed = failures(&f);
        if failed == 0 {
            // Two passes over two transcripts asked it, then the looks.
            assert!(checks > 4, "{checks}");
            assert_eq!(held(&f).ends.len(), 1);
            return;
        }
        assert_eq!(failed, 1, "after {checks}");
        assert_eq!(held(&f).ends, [], "after {checks}");
    }
    panic!("64 checks were too few to record the run end: {failed} failures");
}

#[test]
fn a_transcript_a_stopping_server_had_no_time_to_read_is_audited_as_left() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.ends.deadline = passing_after(0);

    running.stop();

    assert_eq!(details(&f, "ingest_remainder_left").len(), 2);
}

#[test]
fn a_poll_whose_look_runs_out_of_time_is_audited_and_a_later_one_goes_on() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.ends.retry_after = std::time::Duration::ZERO;
    running.ends.deadline = passing_after(1);
    running.bind();

    running.poll();
    assert_eq!(details(&f, "live_ingest_failed"), [TRIED_AGAIN]);
    running.ends.deadline = ends_without_deadline().deadline;
    running.poll();
    running.poll();

    assert_eq!(ended_at(&f), (1, 1));
    assert_eq!(failures(&f), 1);
}

#[test]
fn a_deadline_passes_once_its_time_is_over_and_not_before() {
    let deadline = RunEnds::default().deadline;

    assert!(!deadline(std::time::Duration::from_secs(60 * 60))());
    assert!(deadline(std::time::Duration::ZERO)());
}
