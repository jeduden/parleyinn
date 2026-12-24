//! Run ends as the [`Tracker`] records them, in a store.

use std::collections::BTreeSet;

use administration::home::Home;
use administration::node::Node;
use key::KeyError;
use key::random::{Entropy, OsEntropy};
use key::signing::SeatKey;
use serde_json::json;
use store::{NewEvent, Store, StoreError};

use super::*;
use crate::event_marks::{Answer, Turn};
use crate::spans::Start;
use crate::spans::tests::log;

#[test]
fn a_run_end_whose_key_cannot_be_drawn_is_not_recorded() {
    struct Dry;
    impl Entropy for Dry {
        fn fill(&mut self, _: &mut [u8]) -> Result<(), KeyError> {
            Err(KeyError::Entropy("dry".to_owned()))
        }
    }
    let mut held = Held::reported();
    let mut tracker = Tracker::default();

    let failed = held.record(&mut tracker, "s", &mut Dry);

    assert!(
        matches!(&failed, Err(IngestError::Key(KeyError::Entropy(why))) if why == "dry"),
        "{failed:?}"
    );
    assert_eq!(held.ends(), []);
    assert_eq!(held.record(&mut tracker, "s", &mut OsEntropy).unwrap(), 1);
}

/// The transcript line making the `Agent` calls `ids`.
fn agent_calls(ids: &[&str]) -> serde_json::Value {
    let calls: Vec<_> = ids
        .iter()
        .map(|id| json!({"type": "tool_use", "id": id, "name": "Agent"}))
        .collect();
    json!({"type": "assistant", "sessionId": "s", "message": {"content": calls}})
}

/// A node whose store holds `subagents` foreground subagents' reports.
fn many_reported(subagents: usize) -> Held {
    let held = Held::new();
    let projects = held._dir.path().join("s");
    std::fs::create_dir_all(projects.join("subagents")).unwrap();
    let redactor = redaction::Redactor::new(&[]).unwrap().0;
    let ids: Vec<String> = (0..subagents).map(|n| format!("c{n}")).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let mut reports = format!("{}\n", agent_calls(&ids));
    let mut paths = Vec::new();
    for n in 0..subagents {
        let report = json!({"type": "user", "sessionId": "s",
            "toolUseResult": {"status": "completed", "agentId": format!("a{n}")},
            "message": {"content": [{"type": "tool_result", "tool_use_id": format!("c{n}")}]}});
        reports.push_str(&format!("{report}\n"));
        let child = json!({"type": "assistant", "sessionId": "s", "agentId": format!("a{n}"),
            "message": {"content": []}});
        let path = projects.join(format!("subagents/agent-a{n}.jsonl"));
        std::fs::write(&path, format!("{child}\n")).unwrap();
        paths.push(path);
    }
    let main = held._dir.path().join("s.jsonl");
    std::fs::write(&main, reports).unwrap();
    paths.push(main);
    for path in &paths {
        crate::ingest_path(&held.home, path, &redactor, &mut OsEntropy).unwrap();
    }
    held
}

#[test]
fn run_ends_a_store_refuses_are_not_taken_as_recorded() {
    let mut held = many_reported(150);
    let store = rusqlite::Connection::open(held.home.store()).unwrap();
    // The append fails part way: after the first hundred are in.
    store
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON events WHEN NEW.kind = 'run_end' \
             AND (SELECT count(*) FROM events WHERE kind = 'run_end') >= 100 \
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
    let mut tracker = Tracker::default();

    let failed = held.record(&mut tracker, "s", &mut OsEntropy);

    assert!(matches!(failed, Err(IngestError::Store(_))), "{failed:?}");
    assert_eq!(held.ends().len(), 100);
    store.execute_batch("DROP TRIGGER refuse").unwrap();
    assert_eq!(held.record(&mut tracker, "s", &mut OsEntropy).unwrap(), 50);
    let closed: BTreeSet<Address> = held.ends().iter().map(|e| e.last).collect();
    assert_eq!((held.ends().len(), closed.len()), (150, 150));
}

#[test]
fn a_resumed_harness_session_is_not_ended() {
    let logs = [
        log(1, vec![line(None, 1), observed(false)]),
        log(2, vec![observed(true), line(None, 2)]),
        log(3, vec![observed(false)]),
    ];

    assert_eq!(due(&logs, &[]), []);
}

/// A node in its own home, whose store holds nothing but what it is
/// given.
struct Held {
    _dir: testkit::TempDir,
    home: Home,
    store: Store,
    node: Node,
}

impl Held {
    fn new() -> Self {
        let dir = testkit::TempDir::new().unwrap();
        let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
        home.create().unwrap();
        let mut store = Store::open(&home.store()).unwrap();
        let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
        Self {
            _dir: dir,
            home,
            store,
            node,
        }
    }

    /// A node that ingested the harness session `s`, whose foreground
    /// subagent reported.
    fn reported() -> Self {
        let held = Self::new();
        let projects = held._dir.path().join("s");
        std::fs::create_dir_all(projects.join("subagents")).unwrap();
        let report = json!({"type": "user", "sessionId": "s",
            "toolUseResult": {"status": "completed", "agentId": "a"},
            "message": {"content": [{"type": "tool_result", "tool_use_id": "c"}]}});
        let child = json!({"type": "assistant", "sessionId": "s", "agentId": "a",
            "message": {"content": []}});
        let call = agent_calls(&["c"]);
        let main = held._dir.path().join("s.jsonl");
        let sub = projects.join("subagents/agent-a.jsonl");
        std::fs::write(&main, format!("{call}\n{report}\n")).unwrap();
        std::fs::write(&sub, format!("{child}\n")).unwrap();
        let redactor = redaction::Redactor::new(&[]).unwrap().0;
        for path in [&main, &sub] {
            crate::ingest_path(&held.home, path, &redactor, &mut OsEntropy).unwrap();
        }
        held
    }

    fn record(
        &mut self,
        tracker: &mut Tracker,
        session: &str,
        entropy: &mut dyn Entropy,
    ) -> Result<usize, IngestError> {
        let sessions = BTreeSet::from([session.to_owned()]);
        tracker.record(&mut self.store, &self.node, &sessions, entropy)
    }

    fn ends(&self) -> Vec<RunEnd> {
        recorded(&self.store, self.node.device_writer())
            .unwrap()
            .ends
    }

    fn logs(&self) -> Vec<Log> {
        let key = self.node.device().public();
        own_runs(&self.store, &key)
            .unwrap()
            .into_iter()
            .map(|writer| Log {
                writer,
                events: self.store.log(writer).unwrap().iter().map(marked).collect(),
            })
            .collect()
    }

    /// Holds every writer's log of `other`, as a peer's arrive.
    fn take(&mut self, other: &Self) {
        for seat in other.store.seats().unwrap() {
            self.store.add_seat(&seat).unwrap();
            for stored in other.store.log(seat.writer).unwrap() {
                let event = NewEvent {
                    kind: stored.link.header.kind,
                    provenance: stored.link.header.provenance.clone(),
                    content: stored.content.clone().unwrap(),
                    commitment_key: stored.commitment_key.clone().unwrap(),
                    transcript_timestamp: None,
                };
                self.store.append(seat.writer, &[event]).unwrap();
            }
        }
    }
}

#[test]
fn the_tracker_records_each_run_end_once_for_the_harness_sessions_asked_for() {
    let mut held = Held::reported();

    let other = held
        .record(&mut Tracker::default(), "other", &mut OsEntropy)
        .unwrap();
    let mut tracker = Tracker::default();
    let first = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    let again = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    let restarted = held
        .record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();

    assert_eq!((other, first, again, restarted), (0, 1, 0, 0));
    let ends = held.ends();
    assert_eq!(ends[0].cause, Cause::SubagentResult);
    let logs = held.logs();
    assert_eq!(logs.len(), 2);
    let mut shown: Vec<_> = crate::spans::derive(&logs, &ends)
        .into_iter()
        .map(|s| (s.run.agent_id, s.from.get(), s.to.get(), s.start, s.closed))
        .collect();
    shown.sort_by_key(|s| s.0.clone());
    assert_eq!(
        shown,
        [
            (None, 1, 1, Start::SubagentStart, true),
            (None, 2, 2, Start::SubagentEnd, false),
            (Some("a".to_owned()), 1, 1, Start::Writer, true),
        ]
    );
}

#[test]
fn a_log_that_does_not_read_fails_the_spans_and_the_record_of_run_ends() {
    let mut held = Held::reported();
    let key = held.node.device().public();
    let store = rusqlite::Connection::open(held.home.store()).unwrap();
    let spoil = |sql: &str| {
        let sql = format!("UPDATE events SET provenance = {sql} WHERE kind = 'transcript_line'");
        store.execute(&sql, []).unwrap();
    };
    spoil("provenance || '?'");
    let mut tracker = Tracker::default();

    let listed = spans(&held.store, &key, &[]);
    let failed = held.record(&mut tracker, "s", &mut OsEntropy);

    assert!(
        matches!(listed, Err(StoreError::Corrupt { .. })),
        "{listed:?}"
    );
    assert!(
        matches!(failed, Err(IngestError::Store(StoreError::Corrupt { .. }))),
        "{failed:?}"
    );
    // The failed read asks for the same writers again.
    spoil("rtrim(provenance, '?')");
    assert_eq!(held.record(&mut tracker, "s", &mut OsEntropy).unwrap(), 1);
}

#[test]
fn a_tracker_reads_on_once_a_writer_s_harness_session_is_asked_for() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();

    let before = held.record(&mut tracker, "other", &mut OsEntropy).unwrap();
    let after = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!((before, after), (0, 1));
}

#[test]
fn a_writer_keeps_its_harness_session_past_an_event_that_names_no_run() {
    let mut held = Held::reported();
    let writer = held.logs()[0].writer;
    let observed = NewEvent {
        kind: EventKind::HookObservation,
        provenance: Provenance::Structural,
        content: json!({"hook": "SessionEnd", "harness_session": "s"}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    held.store.append(writer, &[observed]).unwrap();
    let mut tracker = Tracker::default();
    let asked = BTreeSet::from(["s".to_owned()]);
    let other = BTreeSet::from(["other".to_owned()]);

    let key = held.node.device().public();
    tracker.read(&held.store, &key, &asked).unwrap();

    let log = &tracker.index.writers[&writer];
    assert!(!log.skipped(Some(&asked)));
    assert!(log.skipped(Some(&other)));
}

#[test]
fn a_poll_costs_what_it_gained_not_what_the_record_holds() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    let first = tracker.cost();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!(tracker.cost(), first, "nothing gained, nothing done");

    let writer = held.logs()[0].writer;
    let plain = NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Structural,
        content: json!({"line": 9, "text": "{}"}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    held.store.append(writer, &[plain]).unwrap();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    let after = tracker.cost();
    assert_eq!(after.events_read, first.events_read + 1);
    assert_eq!(after.key_loads, first.key_loads);
    assert_eq!(
        after.writers_read,
        first.writers_read + 1,
        "one writer grew"
    );
    assert_eq!(after.runs_weighed, first.runs_weighed + 1);
}

#[test]
fn a_writer_that_names_no_run_keeps_only_what_bears_on_an_end() {
    let mut index = Index::default();
    let report = Marks {
        run: None,
        ..reports(2, "c")
    };

    for (seq, marks) in [(1, observed(false)), (2, Marks::default()), (3, report)] {
        index.take(writer(1), Seq::new(seq).unwrap(), marks);
    }

    assert_eq!(index.writers[&writer(1)].unnamed.len(), 1);
}

#[test]
fn what_a_line_before_the_first_naming_one_says_is_of_the_run_it_names() {
    let report = Marks {
        run: None,
        ..reports(1, "c")
    };
    let logs = [
        log(1, vec![report, line(None, 2)]),
        log(2, vec![line(Some("a"), 1)]),
    ];

    assert_eq!(
        due(&logs, &[]),
        [end(at(2, 1), Cause::SubagentResult, Some(at(1, 1)))]
    );
}

#[test]
fn spans_read_page_by_page_are_those_of_the_whole_logs() {
    let mut held = Held::reported();
    let writer = held.logs()[0].writer;
    let lines: Vec<NewEvent> = (2..600)
        .map(|n| NewEvent {
            kind: EventKind::TranscriptLine,
            provenance: Provenance::Structural,
            content: json!({"line": n, "text": r#"{"sessionId":"s","type":"system","subtype":"compact_boundary"}"#}),
            commitment_key: CommitmentKey::from_bytes([1; 32]),
            transcript_timestamp: None,
        })
        .collect();
    held.store.append(writer, &lines).unwrap();
    held.record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();
    let key = held.node.device().public();
    let ends = held.ends();

    let spans = spans(&held.store, &key, &ends).unwrap();

    assert!(spans.spans.len() > 500, "{}", spans.spans.len());
    assert_eq!(spans.spans, crate::spans::derive(&held.logs(), &ends));
    assert_eq!(spans.purged, 0);
}

#[test]
fn a_new_run_seat_s_log_is_read_without_loading_the_key_set_again() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    let first = tracker.cost();

    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let seat = held
        .node
        .certify_run_seat(&mut held.store, &key, &mut OsEntropy)
        .unwrap();
    let line = NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Structural,
        content: json!({"line": 1, "text": "{\"sessionId\":\"s\"}"}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    held.store.append(seat.writer, &[line]).unwrap();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!(tracker.cost().key_loads, first.key_loads);
    assert_eq!(tracker.cost().events_read, first.events_read + 1);
}

#[test]
fn a_new_device_seat_has_the_key_set_loaded_again() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    let first = tracker.cost();

    held.take(&Held::new());
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!(tracker.cost().key_loads, first.key_loads + 1);
    assert_eq!(tracker.cost().events_read, first.events_read);
}

#[test]
fn a_recorded_run_end_that_does_not_read_is_counted_once() {
    let mut held = Held::reported();
    let unread = NewEvent {
        kind: EventKind::RunEnd,
        provenance: Provenance::Structural,
        content: json!({"cause": "background_end"}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    let device = held.node.device_writer();
    held.store.append(device, &[unread]).unwrap();
    let mut tracker = Tracker::default();

    let count = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!(count, 1);
    assert_eq!(recorded(&held.store, device).unwrap().unread, 1);
    assert_eq!((tracker.take_unread(), tracker.take_unread()), (1, 0));
}

#[test]
fn a_peer_s_runs_and_run_ends_are_no_part_of_this_node_s() {
    let mut peer = Held::reported();
    peer.record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();
    let mut held = Held::new();
    held.take(&peer);

    let count = held
        .record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();

    assert_eq!(count, 0);
    assert_eq!(held.ends(), []);
    assert_eq!(held.logs(), []);
}

#[test]
fn a_run_that_reports_itself_is_looked_at_once() {
    let own = made(Marks {
        answer: Some(Answer::Started {
            call: "c".to_owned(),
            agent: "a".to_owned(),
            continued: false,
        }),
        ..line(Some("a"), 1)
    });
    let logs = [log(1, vec![own, ends(Some("a"), 2, "c")])];

    let due = due(&logs, &[]);

    assert_eq!(due.len(), 1);
    assert_eq!(due[0].cause, Cause::BackgroundEnd);
}

#[test]
fn a_device_seat_whose_log_does_not_read_fails_the_read_of_run_ends() {
    let dir = testkit::TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute("UPDATE events SET provenance = 'x'", [])
        .unwrap();

    assert!(matches!(
        recorded(&store, node.device_writer()),
        Err(StoreError::Corrupt { .. })
    ));
}

#[test]
fn a_stored_typed_line_starts_a_user_turn_only_as_its_provenance_says() {
    let line = json!({"type": "user", "sessionId": "s", "promptSource": "sdk",
        "message": {"content": "hi"}});
    let content = json!({"line": 1, "text": line.to_string()});
    for (provenance, turn) in [
        (Provenance::User, Turn::User),
        (Provenance::HarnessText, Turn::Typed),
    ] {
        let mut held = Held::reported();
        let writer = held.logs()[0].writer;
        let event = NewEvent {
            kind: EventKind::TranscriptLine,
            provenance,
            content: content.clone(),
            commitment_key: CommitmentKey::from_bytes([1; 32]),
            transcript_timestamp: None,
        };
        held.store.append(writer, &[event]).unwrap();

        let log = held
            .logs()
            .into_iter()
            .find(|l| l.writer == writer)
            .unwrap();

        assert_eq!(log.events.last().unwrap().1.turn, Some(turn));
    }
}

/// Runs `sql` on the store of `held`.
fn spoil(held: &Held, sql: &str) {
    rusqlite::Connection::open(held.home.store())
        .unwrap()
        .execute(sql, [])
        .unwrap();
}

/// A run end that does not read, appended to the device seat of `held`.
fn append_end(held: &mut Held) {
    let end = NewEvent {
        kind: EventKind::RunEnd,
        provenance: Provenance::Structural,
        content: json!({}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    let device = held.node.device_writer();
    held.store.append(device, &[end]).unwrap();
}

#[test]
fn run_ends_that_do_not_read_from_the_device_seat_fail_the_record() {
    let mut held = Held::reported();
    append_end(&mut held);
    let mut tracker = Tracker::default();
    let key = held.node.device().public();
    let asked = BTreeSet::from(["s".to_owned()]);
    tracker.read(&held.store, &key, &asked).unwrap();
    spoil(
        &held,
        "UPDATE events SET provenance = 'x' WHERE kind = 'run_end'",
    );

    let failed = held.record(&mut tracker, "s", &mut OsEntropy);

    assert!(
        matches!(failed, Err(IngestError::Store(StoreError::Corrupt { .. }))),
        "{failed:?}"
    );
}

#[test]
fn a_store_that_cannot_list_its_seats_or_writers_fails_the_spans_and_the_record() {
    for sql in [
        "UPDATE seats SET certificate = 'x'",
        "UPDATE events SET writer = 'x' WHERE rowid = (SELECT max(rowid) FROM events)",
    ] {
        let mut held = Held::reported();
        let key = held.node.device().public();
        spoil(&held, sql);
        let mut tracker = Tracker::default();

        let failed = held.record(&mut tracker, "s", &mut OsEntropy);

        assert!(
            matches!(failed, Err(IngestError::Store(_))),
            "{sql}: {failed:?}"
        );
        if sql.contains("seats") {
            assert!(spans(&held.store, &key, &[]).is_err(), "{sql}");
        }
    }
}

#[test]
fn a_device_seat_that_does_not_read_on_fails_the_key_set_s_refresh() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let seat = held
        .node
        .certify_run_seat(&mut held.store, &key, &mut OsEntropy)
        .unwrap();
    let line = NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Structural,
        content: json!({"line": 1, "text": "{}"}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    held.store.append(seat.writer, &[line]).unwrap();
    append_end(&mut held);
    spoil(
        &held,
        "UPDATE events SET provenance = 'x' WHERE kind = 'run_end'",
    );

    let failed = held.record(&mut tracker, "s", &mut OsEntropy);

    assert!(
        matches!(failed, Err(IngestError::Store(StoreError::Corrupt { .. }))),
        "{failed:?}"
    );
    // The key set is loaded again once the log reads.
    spoil(&held, "DELETE FROM events WHERE provenance = 'x'");
    assert_eq!(held.record(&mut tracker, "s", &mut OsEntropy).unwrap(), 0);
}

#[test]
fn a_writer_read_before_its_seat_is_certified_is_read_once_it_is() {
    let mut held = Held::reported();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let writer = WriterId::derive(key.public().as_bytes());
    let line = NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Structural,
        content: json!({"line": 1, "text": "{\"sessionId\":\"s\"}"}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    held.store.append(writer, &[line]).unwrap();
    let mut tracker = Tracker::default();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    let first = tracker.cost();

    held.node
        .certify_run_seat(&mut held.store, &key, &mut OsEntropy)
        .unwrap();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    // Its certificate is in the device seat, which gained; the writer
    // itself gained nothing since.
    assert_eq!(tracker.cost().events_read, first.events_read + 1);
}

#[test]
fn a_writer_of_no_run_of_this_node_is_not_looked_up_until_something_gains() {
    let mut peer = Held::reported();
    peer.record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();
    let mut held = Held::new();
    held.take(&peer);
    let mut tracker = Tracker::default();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    let first = tracker.cost();

    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!(tracker.cost(), first);
}
