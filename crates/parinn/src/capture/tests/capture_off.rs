//! ADM-02 on live ingest: while capture is off a running MCP server
//! records none of its runs' events and serves no run, and it resumes
//! where it stopped once capture is on again.

use administration::act::{Act, record};
use administration::node::Node;
use administration::node_identity::IdentitySource;
use record::event::{EventKind, Provenance};

use super::run_ends::{bound_report, held};
use super::*;
use crate::tests::{DEV, Process, log_with, logged_lines, store_sql};

/// A fixture whose node started, and its server's live ingest, which
/// reads that node's acts.
fn started() -> (Fixture, Node, Running) {
    let mut f = Fixture::new();
    let id = f.dir.path().join("machine-id");
    std::fs::write(&id, "first").unwrap();
    f.home = f.home.with_identity(IdentitySource::Files(vec![id]));
    let mut store = Store::open(&f.home.store()).unwrap();
    let node = Node::open(&f.home, &mut store, &mut OsEntropy).unwrap();
    let running = f.running(Some(HARNESS), None);

    (f, node, running)
}

/// Takes `act` in the node's device seat, as a verb at a terminal does.
fn take(f: &Fixture, node: &Node, act: &Act) {
    let mut store = Store::open(&f.home.store()).unwrap();
    record(&mut store, node, act, &[], &mut OsEntropy).unwrap();
}

/// Runs `statement` on `f`'s store.
pub(super) fn sql(f: &Fixture, statement: &str) {
    let conn = rusqlite::Connection::open(f.home.store()).unwrap();
    conn.execute_batch(statement).unwrap();
}

/// Writes the main run's transcript, its lines numbered `lines`.
fn write_lines(f: &Fixture, lines: std::ops::RangeInclusive<u64>) {
    let text: String = lines.map(|n| line(n, None)).collect();
    std::fs::write(f.main(), text).unwrap();
}

/// The number of each transcript line the store holds, in seq order.
fn recorded(f: &Fixture) -> Vec<u64> {
    let store = Store::open(&f.home.store()).unwrap();
    let writers = store.seats().unwrap().into_iter().map(|s| s.writer);
    writers
        .flat_map(|writer| store.contents(writer, EventKind::TranscriptLine).unwrap())
        .map(|(_, content)| content["line"].as_u64().unwrap())
        .collect()
}

fn serves_a_run(f: &Fixture) -> bool {
    Finder(f.shared.clone()).serving()
}

fn holds_a_binding(f: &Fixture) -> bool {
    Finder(f.shared.clone()).holds_session_binding()
}

#[test]
fn a_server_holds_its_session_binding_from_when_it_takes_it_also_while_capture_is_off() {
    let (f, node, mut running) = started();
    running.look();
    assert!(!holds_a_binding(&f));

    f.bind(SESSION, &f.main(), HARNESS);
    running.look();
    assert!(holds_a_binding(&f));

    take(&f, &node, &Act::CaptureOff);
    running.look();
    assert!(holds_a_binding(&f));
    assert!(!serves_a_run(&f));
}

#[test]
fn once_capture_is_off_a_running_server_records_nothing_more_and_serves_no_run() {
    let (f, node, mut running) = started();
    write_lines(&f, 1..=2);
    f.bind(SESSION, &f.main(), HARNESS);
    running.look();
    assert_eq!(recorded(&f), [1, 2]);
    assert!(serves_a_run(&f));

    take(&f, &node, &Act::CaptureOff);
    write_lines(&f, 1..=3);
    f.bind("later", &f.projects().join("later.jsonl"), HARNESS);
    running.look();
    running.look();

    assert_eq!(recorded(&f), [1, 2]);
    assert!(!serves_a_run(&f));
    let store = Store::open(&f.home.store()).unwrap();
    assert!(store.taken_session_start("later").unwrap().is_none());
    assert_eq!(
        served(&f.home),
        [f.main()],
        "its start marker still says what it resumes (ADM-09)"
    );
}

/// REC-24: a node identity change starts a new device seat, in which a
/// later `parinn uninstall` turns capture off; a server that runs since
/// before the change stops too.
#[test]
fn a_server_running_since_before_a_node_identity_change_stops_once_capture_is_off() {
    let (f, before, mut running) = started();
    write_lines(&f, 1..=1);
    f.bind(SESSION, &f.main(), HARNESS);
    running.look();
    std::fs::write(f.dir.path().join("machine-id"), "second").unwrap();
    let mut store = Store::open(&f.home.store()).unwrap();
    let node = Node::open(&f.home, &mut store, &mut OsEntropy).unwrap();
    assert_ne!(node.device_writer(), before.device_writer());
    write_lines(&f, 1..=2);
    running.look();
    assert_eq!(recorded(&f), [1, 2], "capture is still on");

    take(&f, &node, &Act::CaptureOff);
    write_lines(&f, 1..=3);
    running.look();
    running.look();

    assert_eq!(recorded(&f), [1, 2]);
    assert!(!serves_a_run(&f));
}

/// One uninstall may find the machine changed, turn capture off in the new
/// device seat and remove the device key, all between two rounds.
#[test]
fn a_server_stops_where_one_uninstall_starts_a_new_device_seat_and_removes_its_key() {
    let (f, _, mut running) = started();
    write_lines(&f, 1..=1);
    f.bind(SESSION, &f.main(), HARNESS);
    running.look();
    std::fs::write(f.dir.path().join("machine-id"), "second").unwrap();
    let mut store = Store::open(&f.home.store()).unwrap();
    let node = Node::open(&f.home, &mut store, &mut OsEntropy).unwrap();
    take(&f, &node, &Act::CaptureOff);
    std::fs::remove_file(f.home.root().join("keys").join("device.key")).unwrap();
    write_lines(&f, 1..=2);

    running.look();
    running.look();

    assert_eq!(recorded(&f), [1]);
    assert!(!serves_a_run(&f));
}

#[test]
fn once_capture_is_on_again_a_server_resumes_where_it_stopped() {
    let (f, node, mut running) = started();
    write_lines(&f, 1..=2);
    f.bind(SESSION, &f.main(), HARNESS);
    running.look();
    take(&f, &node, &Act::CaptureOff);
    write_lines(&f, 1..=4);
    f.bind("later", &f.projects().join("later.jsonl"), HARNESS);
    running.look();

    take(&f, &node, &Act::CaptureOn);
    running.look();

    assert_eq!(recorded(&f), [1, 2, 3, 4]);
    assert!(serves_a_run(&f));
    let store = Store::open(&f.home.store()).unwrap();
    assert!(store.taken_session_start("later").unwrap().is_some());
}

/// REC-19: a run seat's open segment closes as the server stops
/// appending to it, once, not in every round.
#[test]
fn a_server_s_open_segments_close_once_as_capture_turns_off() {
    let (f, node, mut running) = started();
    // None closes for its age, however long this test takes.
    running.close_every = Duration::MAX;
    write_lines(&f, 1..=1);
    f.bind(SESSION, &f.main(), HARNESS);
    running.look();
    let (_, writer) = running.seats.runs()[0].clone();
    let append = || {
        let event = store::NewEvent {
            kind: EventKind::HookObservation,
            provenance: Provenance::Structural,
            content: json!({"hook": "SessionStart"}),
            commitment_key: record::commitment::CommitmentKey::from_bytes([4; 32]),
            transcript_timestamp: None,
        };
        let mut store = Store::open(&f.home.store()).unwrap();
        store.append_open(writer, &[event]).unwrap();
    };
    let open = || {
        let store = Store::open(&f.home.store()).unwrap();
        let segments = store.open_segments().unwrap();
        segments.iter().any(|s| s.writer == writer)
    };
    append();
    running.look();
    assert!(open(), "while capture is on it stays open");

    take(&f, &node, &Act::CaptureOff);
    running.look();
    assert!(!open());

    append();
    running.look();
    assert!(open(), "closed once");
}

#[test]
fn a_server_started_while_capture_is_off_records_nothing_until_it_is_on() {
    let (f, node, running) = started();
    take(&f, &node, &Act::CaptureOff);
    write_lines(&f, 1..=1);
    f.bind(SESSION, &f.main(), HARNESS);

    let mut started = running.capture.start();

    assert!(started.sessions.is_empty());
    assert!(!serves_a_run(&f));
    assert_eq!(recorded(&f), Vec::<u64>::new());
    take(&f, &node, &Act::CaptureOn);
    started.look();
    assert_eq!(recorded(&f), [1]);
}

/// A server below no harness process takes no session binding, whether
/// capture is off or on, so it has no run whose capture could be either.
#[test]
fn a_server_below_no_harness_process_records_nothing_and_turns_nothing_off_or_on() {
    let (f, node, mut running) = started();
    running.capture.harness = None;
    write_lines(&f, 1..=1);
    f.bind(SESSION, &f.main(), HARNESS);

    for act in [Act::CaptureOff, Act::CaptureOn] {
        take(&f, &node, &act);
        running.look();

        assert!(running.sessions.is_empty(), "{act:?}");
        assert_eq!(recorded(&f), Vec::<u64>::new(), "{act:?}");
        assert!(!serves_a_run(&f), "{act:?}");
        assert!(!f.shared.off.load(Ordering::SeqCst), "{act:?}");
    }
    let store = Store::open(&f.home.store()).unwrap();
    assert!(store.taken_session_start(SESSION).unwrap().is_none());
}

/// ADM-02: `parinn uninstall` may have turned capture off where the acts
/// do not read, so a server records nothing before it read them once.
#[test]
fn a_server_records_nothing_until_it_read_whether_capture_is_on() {
    let (f, node, running) = started();
    take(&f, &node, &Act::CounterAck { through: None });
    write_lines(&f, 1..=1);
    f.bind(SESSION, &f.main(), HARNESS);
    let act = |content: &str| {
        let set = format!("UPDATE events SET content = {content}");
        sql(&f, &format!("{set} WHERE kind = 'principal_act'"));
    };
    act("CAST(x'ff' AS TEXT)");

    let mut started = running.capture.start();

    assert!(started.sessions.is_empty());
    assert!(!serves_a_run(&f));
    assert_eq!(recorded(&f), Vec::<u64>::new());
    assert_eq!(f.counted(), ["capture_unread"]);
    act("'{}'");
    started.look();
    assert_eq!(recorded(&f), [1]);
}

/// I6: a round that cannot read whether capture is on leaves it as it was
/// and is audited once until a round can.
#[test]
fn a_round_that_cannot_read_whether_capture_is_on_is_audited_once_until_one_can() {
    let (f, _node, mut running) = started();
    running.look();
    assert_eq!(f.counted(), Vec::<String>::new());

    for failures in 1..=2 {
        sql(&f, "ALTER TABLE events RENAME TO gone");
        running.look();
        running.look();
        assert_eq!(f.counted(), vec!["capture_unread"; failures]);
        assert!(!f.shared.off.load(Ordering::SeqCst), "on, as read last");

        sql(&f, "ALTER TABLE gone RENAME TO events");
        running.look();
    }
}

/// ADM-02, I6: a round whose store does not open goes by what was read
/// last, and leaves the session bindings to one whose store does.
#[test]
fn a_round_whose_store_does_not_open_leaves_its_bindings_to_the_next() {
    let (f, _node, mut running) = started();
    running.look();
    write_lines(&f, 1..=1);
    f.bind(SESSION, &f.main(), HARNESS);
    let (store, aside) = (f.home.store(), f.dir.path().join("aside.db"));
    std::fs::rename(&store, &aside).unwrap();
    std::fs::create_dir(&store).unwrap();

    running.look();

    assert!(!f.shared.off.load(Ordering::SeqCst), "on, as read last");
    assert!(running.sessions.is_empty());
    assert_eq!(f.counted(), ["capture_unread"]);
    std::fs::remove_dir(&store).unwrap();
    std::fs::rename(&aside, &store).unwrap();
    running.look();
    assert_eq!(recorded(&f), [1]);
}

/// ENG-04: the audit entry says that it does not read, the log says why.
#[test]
fn an_mcp_server_logs_why_whether_capture_is_on_does_not_read() {
    let mut p = Process::new();
    let start = crate::hook_handlers::tests::session_start(&p, SESSION, "startup");
    p.lines = vec![start];
    p.invoke(&["hook", "SessionStart"], &DEV);
    p.invoke(&["uninstall"], &DEV);
    store_sql(
        &p,
        "UPDATE events SET content = '{' WHERE kind = 'principal_act'",
    );
    p.lines = Vec::new();

    let mut ran = None;
    log_with(&p, None, || ran = Some(p.invoke(&["mcp"], &DEV)));

    let logged = logged_lines(&p);
    let said: Vec<_> = logged
        .iter()
        .filter(|line| line["msg"] == "read whether capture is on")
        .filter_map(|line| line["fields"]["error"].as_str())
        .collect();
    assert_eq!(said.len(), 1, "{ran:?}: {logged:?}");
    assert!(said[0].contains(" is corrupt: content: "), "{said:?}");
}

/// REC-13: a server that stops while capture is off audits what it left,
/// as any that stops short of a transcript's end does.
#[test]
fn a_server_that_stops_while_capture_is_off_audits_what_it_left() {
    let (f, node, mut running) = started();
    write_lines(&f, 1..=1);
    f.bind(SESSION, &f.main(), HARNESS);
    running.look();
    take(&f, &node, &Act::CaptureOff);
    write_lines(&f, 1..=2);

    f.shared.stop();
    running.run();

    assert_eq!(f.counted(), ["ingest_remainder_left"]);
    assert_eq!(recorded(&f), [1]);
    assert_eq!(f.markers(), Vec::<PathBuf>::new());
}

/// `parinn mcp` after `parinn uninstall`: it holds no session binding,
/// so it serves a call at once under no run, where one that held it would
/// wait for the call's transcript line and refuse it (PRV-14).
#[test]
fn an_mcp_server_started_after_an_uninstall_records_no_run_and_still_recalls() {
    let mut p = Process::new();
    let session = "5e55a0de-0000-4000-8000-0000000000f1";
    let start = crate::hook_handlers::tests::session_start(&p, session, "startup");
    let input: Value = serde_json::from_str(&start).unwrap();
    std::fs::write(input["transcript_path"].as_str().unwrap(), line(1, None)).unwrap();
    p.lines = vec![start];
    p.invoke(&["hook", "SessionStart"], &DEV);
    let (code, _, err) = p.invoke(&["uninstall"], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let call = |id: u64, tool: &str, arguments: Value| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {
            "name": tool,
            "arguments": arguments,
            "_meta": {"claudecode/toolUseId": "toolu_1"},
        }})
        .to_string()
    };
    p.lines = vec![
        call(1, "mcp_server_get", json!({})),
        call(2, "event_search", json!({"query": "x", "scope": "room"})),
    ];

    let (code, out, err) = p.invoke(&["mcp"], &DEV);

    assert_eq!((code, err.as_str()), (crate::EXIT_OK, ""));
    let replies: Vec<Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let state: Value =
        serde_json::from_str(replies[0]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(state["session_binding"], "not_held", "{state}");
    assert_eq!(replies[1]["result"]["isError"], false, "{out}");
    let store = Store::open(&p.parinn_home().join("store.db")).unwrap();
    assert!(store.taken_session_start(session).unwrap().is_none());
    let seats = store.seats().unwrap();
    assert!(seats.iter().all(administration::origin::is_device_seat));
    // The recall is recorded all the same, in the device seat (RCL-07).
    let recalls = |seat: &store::StoredSeat| {
        let held = store.contents(seat.writer, EventKind::Recall).unwrap();
        held.len()
    };
    assert_eq!(seats.iter().map(recalls).sum::<usize>(), 1);
}

/// LMK-01: a run end that the last round before capture turned off left
/// waiting is recorded neither by a later round nor as the server stops.
#[test]
fn once_capture_is_off_a_server_records_no_run_end_in_a_round_or_at_stop() {
    let (f, node, mut running) = started();
    bound_report(&f);
    running.look();
    assert!(running.ends.ready(), "the next round would record it");
    take(&f, &node, &Act::CaptureOff);

    running.look();
    assert_eq!(held(&f).ends, []);
    running.stop();

    assert_eq!(held(&f).ends, []);
}
