//! Live ingest's record of run ends (LMK-01).

use administration::node::Node;
use administration::origin::DeviceKeys;

use super::*;
use crate::tests::{Process, log_with, logged_lines};

#[test]
fn run_ends_that_cannot_be_recorded_are_audited() {
    let f = Fixture::new();
    f.home.create().unwrap();
    let mut running = f.running(Some(HARNESS), None);

    // A home no node started in has no device seat to record them in.
    running.record_run_ends();

    assert_eq!(f.counted(), ["live_ingest_failed"]);
}

#[test]
fn a_store_that_does_not_open_leaves_run_ends_unrecorded_and_audited() {
    let f = Fixture::new();
    f.home.create().unwrap();
    std::fs::create_dir_all(f.home.store()).unwrap();
    let mut running = f.running(Some(HARNESS), None);

    running.record_run_ends();

    assert_eq!(f.counted(), ["live_ingest_failed"]);
}

/// Binds a harness session whose foreground subagent reported.
fn bound_report(f: &Fixture) {
    let report = json!({"type": "user", "sessionId": SESSION,
        "toolUseResult": {"status": "completed", "agentId": "a"},
        "message": {"content": [{"type": "tool_result", "tool_use_id": "c"}]}});
    let child = json!({"type": "assistant", "sessionId": SESSION, "agentId": "a",
        "message": {"content": []}});
    let call = json!({"type": "assistant", "sessionId": SESSION,
        "message": {"content": [{"type": "tool_use", "id": "c", "name": "Agent"}]}});
    std::fs::write(f.main(), format!("{call}\n{report}\n")).unwrap();
    std::fs::write(f.subagent("a"), format!("{child}\n")).unwrap();
    let mut store = Store::open(&f.home.store()).unwrap();
    Node::open(&f.home, &mut store, &mut OsEntropy).unwrap();
    f.bind(SESSION, &f.main(), HARNESS);
}

/// The run ends the node's device seat holds.
fn held(f: &Fixture) -> ingest::run_end::Recorded {
    let store = Store::open(&f.home.store()).unwrap();
    let node = Node::find(&f.home, &store).unwrap();
    let keys = DeviceKeys::load(&store, &node.device().public()).unwrap();
    ingest::run_end::recorded(&store, &keys).unwrap()
}

#[test]
fn a_read_that_gains_a_report_records_the_run_end() {
    let f = Fixture::new();
    bound_report(&f);

    let mut running = f.running(Some(HARNESS), None);
    running.bind();

    running.poll();

    assert_eq!(held(&f).ends.len(), 1, "{:?}", f.counted());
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

    log_with(&p, None, || running.record_run_ends());

    let lines = logged_lines(&p);
    let error = lines
        .iter()
        .find(|l| l.to_string().contains("record run ends"))
        .map(ToString::to_string)
        .unwrap_or_default();
    assert!(error.contains("Admin(Key("), "{lines:?}");
}

#[test]
fn a_later_read_neither_reopens_the_store_nor_finds_the_node_again() {
    let f = Fixture::new();
    bound_report(&f);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    // With its key gone, finding the node again would fail, and be
    // audited; with its file gone, opening the store again would make an
    // empty one.
    std::fs::remove_dir_all(f.home.keys()).unwrap();
    std::fs::remove_file(f.home.store()).unwrap();
    let before = f.counted();

    running.record_run_ends();

    assert_eq!(f.counted(), before);
    assert!(!f.home.store().exists());
}

#[test]
fn starting_reads_no_run_ends_and_the_first_poll_records_them() {
    let f = Fixture::new();
    bound_report(&f);
    let capture = f.running(Some(HARNESS), None).capture;

    let mut running = capture.start();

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

    running.poll();
    running.poll();
    running.poll();

    assert_eq!(failures(&f), 1, "{:?}", f.counted());
}
