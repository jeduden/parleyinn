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
use crate::spans::tests::{log, run, writer};

fn at(n: u8, seq: u64) -> Address {
    Address::new(writer(n), Seq::new(seq).unwrap())
}

fn line(agent: Option<&str>, number: u64) -> Marks {
    Marks {
        line: Some(number),
        run: Some(run(agent)),
        at: Some(format!("2026-01-01T00:00:{number:02}Z")),
        ..Marks::default()
    }
}

fn answer(number: u64, answer: Answer) -> Marks {
    Marks {
        answer: Some(answer),
        ..line(None, number)
    }
}

fn started(number: u64, call: &str, continued: bool) -> Marks {
    answer(
        number,
        Answer::Started {
            call: call.to_owned(),
            agent: "a".to_owned(),
            continued,
        },
    )
}

/// The background-end line, at `number`, of the call `call` in the run
/// of `agent`.
fn ends(agent: Option<&str>, number: u64, call: &str) -> Marks {
    Marks {
        ended_call: Some(call.to_owned()),
        ..line(agent, number)
    }
}

fn observed(start: bool) -> Marks {
    Marks {
        harness_session_observed: Some(start),
        ..Marks::default()
    }
}

fn end(last: Address, cause: Cause, ended_by: Option<Address>) -> RunEnd {
    RunEnd {
        last,
        cause,
        ended_by,
    }
}

#[test]
fn a_run_end_reads_back_what_it_records() {
    for cause in [
        Cause::SubagentResult,
        Cause::BackgroundEnd,
        Cause::HarnessSessionEnd,
    ] {
        for ended_by in [None, Some(at(2, 4))] {
            let recorded = end(at(1, 3), cause, ended_by);
            assert_eq!(RunEnd::parse(&recorded.content()), Some(recorded));
        }
    }
    for unread in [
        json!({}),
        json!({"last": at(1, 1).to_string(), "cause": "background_end", "ended_by": "x"}),
        json!({"last": "x", "cause": "background_end"}),
        json!({"last": at(1, 1).to_string(), "cause": "x"}),
        json!({"last": at(1, 1).to_string()}),
    ] {
        assert_eq!(RunEnd::parse(&unread), None, "{unread}");
    }
}

#[test]
fn a_foreground_subagent_s_run_ends_at_its_report_once() {
    let report = answer(
        2,
        Answer::Report {
            call: "r".to_owned(),
            agent: "a".to_owned(),
        },
    );
    let logs = [
        log(1, vec![line(None, 1), report]),
        log(2, vec![line(Some("a"), 1), line(Some("a"), 2)]),
    ];

    let due = due(&logs, &[]);

    let want = end(at(2, 2), Cause::SubagentResult, Some(at(1, 2)));
    assert_eq!(due, [want]);
    assert_eq!(super::due(&logs, &due), []);
}

#[test]
fn an_interim_background_end_line_ends_nothing() {
    // The subagent runs a call in the background when its parent's first
    // background-end line comes; its second comes after that call's.
    let child = vec![
        line(Some("a"), 1),
        Marks {
            answer: Some(Answer::Background {
                call: "bash".to_owned(),
            }),
            ..line(Some("a"), 3)
        },
        ends(Some("a"), 6, "bash"),
    ];
    let interim = [
        log(1, vec![started(2, "c", false), ends(None, 4, "c")]),
        log(2, child.clone()),
    ];
    let last = [
        log(
            1,
            vec![
                started(2, "c", false),
                ends(None, 4, "c"),
                ends(None, 8, "c"),
            ],
        ),
        log(2, child),
    ];

    assert_eq!(due(&interim, &[]), []);
    assert_eq!(
        due(&last, &[]),
        [end(at(2, 3), Cause::BackgroundEnd, Some(at(1, 3)))]
    );
}

#[test]
fn a_call_still_run_by_a_run_below_keeps_the_run_open() {
    let grandchild = Marks {
        answer: Some(Answer::Started {
            call: "g".to_owned(),
            agent: "b".to_owned(),
            continued: false,
        }),
        ..line(Some("a"), 3)
    };
    let logs = [
        log(1, vec![started(1, "c", false), ends(None, 5, "c")]),
        log(2, vec![line(Some("a"), 2), grandchild]),
        log(
            3,
            vec![Marks {
                answer: Some(Answer::Background {
                    call: "bash".to_owned(),
                }),
                ..line(Some("b"), 4)
            }],
        ),
    ];

    assert_eq!(due(&logs, &[]), []);
}

#[test]
fn a_continued_run_ends_at_the_line_that_ends_its_continuation() {
    let report = answer(
        2,
        Answer::Report {
            call: "r".to_owned(),
            agent: "a".to_owned(),
        },
    );
    let continued = started(3, "m", true);
    let child = vec![line(Some("a"), 1), line(Some("a"), 4)];
    let running = [
        log(1, vec![report.clone(), continued.clone()]),
        log(2, child.clone()),
    ];
    let done = [
        log(1, vec![report, continued, ends(None, 5, "m")]),
        log(2, child),
    ];

    assert_eq!(due(&running, &[]), []);
    assert_eq!(
        due(&done, &[]),
        [end(at(2, 2), Cause::BackgroundEnd, Some(at(1, 3)))]
    );
}

/// The report, at `number`, the `Agent` call `call` got of the run `a`.
fn reports(number: u64, call: &str) -> Marks {
    answer(
        number,
        Answer::Report {
            call: call.to_owned(),
            agent: "a".to_owned(),
        },
    )
}

#[test]
fn an_agent_id_two_calls_claim_is_ended_by_neither() {
    let child = vec![line(Some("a"), 1)];
    let background = [
        log(
            1,
            vec![
                started(2, "c", false),
                started(3, "d", false),
                ends(None, 4, "c"),
                ends(None, 5, "d"),
            ],
        ),
        log(2, child.clone()),
    ];
    let foreground = [
        log(1, vec![reports(2, "c"), reports(3, "d")]),
        log(2, child),
    ];

    assert_eq!(due(&background, &[]), []);
    assert_eq!(due(&foreground, &[]), []);
}

#[test]
fn one_call_s_result_read_twice_is_one_claim() {
    // As a rewritten transcript holds it.
    let rewritten = [
        log(1, vec![reports(2, "c"), reports(3, "c")]),
        log(2, vec![line(Some("a"), 1)]),
    ];

    assert_eq!(
        due(&rewritten, &[]),
        [end(at(2, 1), Cause::SubagentResult, Some(at(1, 2)))]
    );
}

#[test]
fn a_continuation_ends_a_run_whatever_claimed_its_agent_id() {
    let logs = [
        log(
            1,
            vec![
                reports(2, "c"),
                reports(3, "d"),
                started(4, "m", true),
                ends(None, 5, "m"),
            ],
        ),
        log(2, vec![line(Some("a"), 1)]),
    ];

    assert_eq!(
        due(&logs, &[]),
        [end(at(2, 1), Cause::BackgroundEnd, Some(at(1, 4)))]
    );
}

#[test]
fn a_line_that_ended_a_run_does_not_end_it_again_once_the_run_gains_a_line() {
    let parent = log(1, vec![line(None, 1), reports(2, "c")]);
    let before = [parent.clone(), log(2, vec![line(Some("a"), 1)])];
    let after = [parent, log(2, vec![line(Some("a"), 1), line(Some("a"), 3)])];
    let recorded = due(&before, &[]);
    assert_eq!(recorded.len(), 1);

    assert_eq!(due(&after, &recorded), []);
}

#[test]
fn a_writer_that_leaves_a_main_run_ended_elsewhere_ends_its_harness_session_s_runs() {
    let mut index = Index::default();
    let feed = |index: &mut Index, log: Log| {
        for (seq, marks) in log.events {
            index.take(log.writer, seq, marks);
        }
    };
    feed(&mut index, log(1, vec![line(None, 1), observed(false)]));
    feed(&mut index, log(2, vec![line(None, 2)]));
    feed(&mut index, log(3, vec![line(Some("r"), 1)]));
    assert_eq!(index.due(None, &Ends::default()).0, []);
    index.settle(&BTreeSet::from(["s".to_owned()]));

    let elsewhere = Marks {
        run: Some(run(Some("z"))),
        ..line(None, 3)
    };
    index.take(writer(2), Seq::new(2).unwrap(), elsewhere);

    let ended: Vec<Address> = index
        .due(None, &Ends::default())
        .0
        .iter()
        .map(|e| e.last)
        .collect();
    assert_eq!(ended, [at(1, 2), at(3, 1), at(2, 2)]);
}

#[test]
fn a_continuing_call_keeps_no_run_from_ending() {
    let continues = Marks {
        answer: Some(Answer::Started {
            call: "m".to_owned(),
            agent: "y".to_owned(),
            continued: true,
        }),
        ..line(Some("a"), 2)
    };
    let logs = [
        log(1, vec![started(1, "c", false), ends(None, 5, "c")]),
        log(2, vec![continues]),
    ];

    assert_eq!(
        due(&logs, &[]),
        [end(at(2, 1), Cause::BackgroundEnd, Some(at(1, 2)))]
    );
}

#[test]
fn a_harness_session_s_end_ends_each_of_its_runs_still_open() {
    let logs = [
        log(1, vec![line(None, 1), observed(false)]),
        log(2, vec![line(Some("a"), 1)]),
    ];

    assert_eq!(
        due(&logs, &[]),
        [
            end(at(1, 2), Cause::HarnessSessionEnd, None),
            end(at(2, 1), Cause::HarnessSessionEnd, None),
        ]
    );
}

#[test]
fn a_recorded_harness_session_end_is_not_recorded_again() {
    let logs = [log(1, vec![line(None, 1), observed(false)])];

    let due = due(&logs, &[]);

    assert_eq!(due.len(), 1);
    assert_eq!(super::due(&logs, &due), []);
}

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

/// A node whose store holds `subagents` foreground subagents' reports.
fn many_reported(subagents: usize) -> Held {
    let held = Held::new();
    let projects = held._dir.path().join("s");
    std::fs::create_dir_all(projects.join("subagents")).unwrap();
    let redactor = redaction::Redactor::new(&[]).unwrap().0;
    let mut reports = String::new();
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
        let main = held._dir.path().join("s.jsonl");
        let sub = projects.join("subagents/agent-a.jsonl");
        std::fs::write(&main, format!("{report}\n")).unwrap();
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
    assert!(crate::spans::derive(&logs, &ends).iter().any(|s| s.closed));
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

    assert!(spans.len() > 500, "{}", spans.len());
    assert_eq!(spans, crate::spans::derive(&held.logs(), &ends));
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
    let own = Marks {
        answer: Some(Answer::Started {
            call: "c".to_owned(),
            agent: "a".to_owned(),
            continued: false,
        }),
        ..line(Some("a"), 1)
    };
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
fn a_writer_whose_lines_name_no_run_ends_nothing() {
    assert_eq!(due(&[log(1, vec![observed(false)])], &[]), []);
}

#[test]
fn a_run_ends_at_the_writer_holding_its_latest_line_whatever_the_writers_order() {
    let mut logs = [
        log(1, vec![line(None, 2), observed(false)]),
        log(2, vec![line(None, 1)]),
    ];
    let want = [end(at(1, 2), Cause::HarnessSessionEnd, None)];

    assert_eq!(due(&logs, &[]), want);
    logs.reverse();
    assert_eq!(due(&logs, &[]), want);
}

#[test]
fn subagent_claims_that_form_a_cycle_are_looked_at_once() {
    // `a` reports `b`, whose log holds a continuation of `a` that ended.
    let report = Marks {
        answer: Some(Answer::Report {
            call: "r".to_owned(),
            agent: "b".to_owned(),
        }),
        ..line(Some("a"), 1)
    };
    let back = Marks {
        answer: Some(Answer::Started {
            call: "m".to_owned(),
            agent: "a".to_owned(),
            continued: true,
        }),
        ..line(Some("b"), 2)
    };
    let logs = [
        log(1, vec![started(1, "c", false), ends(None, 5, "c")]),
        log(2, vec![report]),
        log(3, vec![back, ends(Some("b"), 3, "m")]),
    ];

    let due = due(&logs, &[]);

    // `b`'s own report, in `a`'s log, ends it: one end for each run.
    let a = end(at(2, 1), Cause::BackgroundEnd, Some(at(1, 2)));
    let b = end(at(3, 2), Cause::SubagentResult, Some(at(2, 1)));
    assert_eq!(due, [a, b]);
}

/// A line of the harness session `session`.
fn of(session: &str, agent: Option<&str>, number: u64) -> Marks {
    Marks {
        run: Some(RunKey {
            agent_id: agent.map(str::to_owned),
            harness_session: session.to_owned(),
        }),
        ..line(None, number)
    }
}

/// Logs with every way a run ends, in three harness sessions.
fn every_way() -> Vec<Log> {
    let started = |number, call: &str, agent: &str, continued| {
        answer(
            number,
            Answer::Started {
                call: call.to_owned(),
                agent: agent.to_owned(),
                continued,
            },
        )
    };
    let report = |number, call: &str, agent: &str| {
        answer(
            number,
            Answer::Report {
                call: call.to_owned(),
                agent: agent.to_owned(),
            },
        )
    };
    let background = |agent: &str, number, call: &str| Marks {
        answer: Some(Answer::Background {
            call: call.to_owned(),
        }),
        ..line(Some(agent), number)
    };
    let other = |number| Marks {
        run: Some(RunKey {
            agent_id: None,
            harness_session: "t".to_owned(),
        }),
        ..line(None, number)
    };
    let parent = vec![
        observed(true),
        report(2, "r", "f"),
        started(3, "c", "b", false),
        ends(None, 5, "c"),
        ends(None, 9, "c"),
        started(10, "m", "f", true),
        ends(None, 11, "m"),
        ends(None, 15, "m"),
        report(16, "x", "d"),
        report(17, "y", "d"),
        observed(false),
        line(None, 30),
    ];
    let child = vec![
        line(Some("b"), 4),
        background("b", 4, "bash"),
        ends(Some("b"), 7, "bash"),
        line(Some("b"), 8),
    ];
    let continued = vec![
        line(Some("f"), 1),
        background("f", 10, "tail"),
        ends(Some("f"), 13, "tail"),
        started(14, "g", "e", false),
    ];
    let grandchild = vec![line(Some("e"), 14), ends(Some("e"), 18, "g")];

    vec![
        log(1, parent),
        log(2, child),
        log(3, continued),
        log(4, grandchild),
        log(5, vec![line(Some("d"), 12)]),
        log(6, vec![other(1), observed(false)]),
        // A writer whose lines move from one run to another.
        log(7, vec![line(Some("m1"), 1), line(Some("m2"), 2), other(3)]),
        // A main run whose ended writer is shadowed by one that moves
        // away, which ends its harness session and each run of it.
        log(8, vec![of("u", None, 1), observed(false)]),
        log(9, vec![of("u", None, 2), of("u", Some("z"), 3)]),
        log(10, vec![of("u", Some("r"), 1)]),
    ]
}

#[test]
fn taking_events_in_as_they_arrive_ends_what_a_read_from_scratch_ends() {
    let logs = every_way();
    let mut ended = 0;
    // A small generator, so each arrival order is the same on every run.
    let mut state = 7_u64;
    let mut next = move |n: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        usize::try_from(state >> 33).unwrap() % n
    };
    for order in 0..300 {
        let mut index = Index::default();
        let mut ends = Ends::default();
        let mut recorded = Vec::new();
        let mut held: Vec<Log> = logs
            .iter()
            .map(|l| Log {
                writer: l.writer,
                events: Vec::new(),
            })
            .collect();
        loop {
            let left: Vec<usize> = (0..logs.len())
                .filter(|&i| held[i].events.len() < logs[i].events.len())
                .collect();
            if left.is_empty() {
                break;
            }
            // Some polls gain one event, others several.
            for _ in 0..=next(3) {
                let i = left[next(left.len())];
                // A writer drawn again may have no event left.
                let Some((seq, marks)) = logs[i].events.get(held[i].events.len()) else {
                    assert_eq!(held[i].events.len(), logs[i].events.len());
                    continue;
                };
                held[i].events.push((*seq, marks.clone()));
                index.take(logs[i].writer, *seq, marks.clone());
            }

            let got = index.due(None, &ends).0;

            assert_eq!(got, due(&held, &recorded), "order {order}: {held:?}");
            ends.add(&got);
            recorded.extend(&got);
            index.settle(&["s", "t", "u"].map(str::to_owned).into());
        }
        ended += recorded.len();
    }

    assert!(ended > 1_000, "{ended}");
}

#[test]
fn a_typed_line_the_record_does_not_call_the_user_s_starts_a_tool_turn() {
    let line = json!({"type": "user", "sessionId": "s", "promptSource": "sdk",
        "message": {"content": "hi"}});
    let content = json!({"line": 1, "text": line.to_string()});
    for (provenance, turn) in [
        (Provenance::User, Turn::User),
        (Provenance::HarnessText, Turn::Tool),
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
