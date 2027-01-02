//! Run ends as the [`Tracker`] records them, in a store.

use std::collections::BTreeSet;
use std::mem::MaybeUninit;
use std::path::PathBuf;

use administration::home::Home;
use administration::node::Node;
use administration::node_identity::IdentitySource;
use administration::purge::{Planned, Reason, plan};
use key::KeyError;
use key::random::{Entropy, OsEntropy};
use redaction::Redactor;
use serde_json::{Value, json};
use store::{NewEvent, Store, StoreError};

use super::*;
use crate::live::{RunSeats, ingest_live};
use crate::spans::Start;
use crate::spans::tests::log;

mod deadline;

/// The transcript line of `harness_session` making the `Agent` calls
/// `ids`.
fn agent_calls(harness_session: &str, ids: &[&str]) -> Value {
    let calls: Vec<_> = ids
        .iter()
        .map(|id| json!({"type": "tool_use", "id": id, "name": "Agent"}))
        .collect();
    json!({"type": "assistant", "sessionId": harness_session, "message": {"content": calls}})
}

/// The report, in the transcript of `harness_session`, that the call
/// `call` got of the subagent `agent`.
fn report(harness_session: &str, call: &str, agent: &str) -> Value {
    json!({"type": "user", "sessionId": harness_session,
        "toolUseResult": {"status": "completed", "agentId": agent},
        "message": {"content": [{"type": "tool_result", "tool_use_id": call}]}})
}

/// A reply of the subagent `agent` of `harness_session`, or of its main
/// agent.
fn reply(harness_session: &str, agent: Option<&str>) -> Value {
    json!({"type": "assistant", "sessionId": harness_session, "agentId": agent,
        "message": {"content": []}})
}

/// A structural event of `kind` holding `content`.
fn event(kind: EventKind, content: Value) -> NewEvent {
    NewEvent {
        kind,
        provenance: Provenance::Structural,
        content,
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    }
}

/// The event of the transcript line `line`, whose number is `number`.
fn line_event(number: u64, line: &Value) -> NewEvent {
    event(
        EventKind::TranscriptLine,
        json!({"line": number, "text": line.to_string()}),
    )
}

/// Where the transcript of the subagent `a` of the harness session `s`
/// lies.
const SUBAGENT: &str = "s/subagents/agent-a.jsonl";

/// A node in its own home, whose store holds nothing but what it is
/// given.
struct Held {
    dir: testkit::TempDir,
    home: Home,
    store: Store,
    node: Node,
}

impl Held {
    fn new() -> Self {
        let dir = testkit::TempDir::new().unwrap();
        let machine = dir.path().join("machine-id");
        std::fs::write(&machine, "first\n").unwrap();
        let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
            .unwrap()
            .with_identity(IdentitySource::Files(vec![machine]));
        home.create().unwrap();
        let mut store = Store::open(&home.store()).unwrap();
        let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
        Self {
            dir,
            home,
            store,
            node,
        }
    }

    /// Starts the node again on another machine, a node identity change
    /// that replaces its device key (REC-24).
    fn change_identity(&mut self) {
        std::fs::write(self.dir.path().join("machine-id"), "second\n").unwrap();
        self.node = Node::open(&self.home, &mut self.store, &mut OsEntropy).unwrap();
    }

    /// A node that ingested the harness session `s`, whose foreground
    /// subagent reported.
    fn reported() -> Self {
        let held = Self::new();
        held.ingest_reported("s");

        held
    }

    /// Ingests `harness_session`, whose foreground subagent `a` reported,
    /// two lines of its main run and one of the subagent's; the main
    /// run's writer.
    fn ingest_reported(&self, harness_session: &str) -> WriterId {
        let lines = [
            agent_calls(harness_session, &["c"]),
            report(harness_session, "c", "a"),
        ];
        let main = self.ingest(&format!("{harness_session}.jsonl"), &lines);
        let subagent = format!("{harness_session}/subagents/agent-a.jsonl");
        self.ingest(&subagent, &[reply(harness_session, Some("a"))]);

        main
    }

    /// Ingests the transcript at `path`, which holds `lines`, as `parinn
    /// ingest` does; its own run's writer.
    fn ingest(&self, path: &str, lines: &[Value]) -> WriterId {
        let path = self.write(path, lines);
        let redactor = Redactor::new(&[]).unwrap().0;
        let ingested = crate::ingest_path(&self.home, &path, &redactor, &mut OsEntropy);

        ingested.unwrap().writer
    }

    /// Ingests what the transcript at `path` gained, which now holds
    /// `lines`, as an MCP server holding `seats` does; its own run's
    /// writer.
    fn ingest_live(&self, path: &str, lines: &[Value], seats: &mut RunSeats) -> WriterId {
        let path = self.write(path, lines);
        let redactor = Redactor::new(&[]).unwrap().0;
        let inputs = crate::Inputs::default();
        let gained = ingest_live(
            &self.home,
            &path,
            &redactor,
            &inputs,
            seats,
            None,
            &mut OsEntropy,
            &|| false,
        );

        gained.unwrap().unwrap().writer
    }

    /// Writes the transcript at `path`, holding `lines`; where it lies.
    fn write(&self, path: &str, lines: &[Value]) -> PathBuf {
        let path = self.dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        std::fs::write(&path, text).unwrap();

        path
    }

    /// Has `tracker` look for the run ends of `harness_session` once, as
    /// after a read of every transcript; whether one waits.
    fn call(
        &mut self,
        tracker: &mut Tracker,
        harness_session: &str,
        entropy: &mut dyn Entropy,
    ) -> Result<bool, IngestError> {
        let harness_sessions = BTreeSet::from([harness_session.to_owned()]);
        tracker.record(
            &mut self.store,
            &self.node,
            &harness_sessions,
            entropy,
            &|| false,
        )
    }

    /// Has it look once, and again if a run end waits, which leaves none
    /// waiting; how many it recorded.
    fn record(
        &mut self,
        tracker: &mut Tracker,
        harness_session: &str,
        entropy: &mut dyn Entropy,
    ) -> Result<u32, IngestError> {
        let before = self.run_ends();
        if self.call(tracker, harness_session, entropy)? {
            assert!(
                !self.call(tracker, harness_session, entropy)?,
                "one waits on"
            );
        }

        Ok(self.run_ends() - before)
    }

    /// How many run ends the store holds, whether or not they read.
    fn run_ends(&self) -> u32 {
        rusqlite::Connection::open(self.home.store())
            .unwrap()
            .query_row(
                "SELECT count(*) FROM events WHERE kind = 'run_end'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn keys(&self) -> DeviceKeys {
        DeviceKeys::load(&self.store, &self.node.device().public()).unwrap()
    }

    fn ends(&self) -> Vec<RunEnd> {
        recorded(&self.store, &self.keys(), &|| false).unwrap().ends
    }

    fn spans(&self) -> Result<Read, IngestError> {
        spans(&self.store, &self.keys(), &self.ends(), None, &|| false)
    }

    fn logs(&self) -> Vec<Log> {
        run_writers(&self.store, &self.keys(), &|_| true)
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

    /// Appends to `writer`'s log an observation, by `hook`, of
    /// `harness_session`, whose hook order is `order`.
    fn observe(&mut self, writer: WriterId, hook: &str, harness_session: &str, order: u64) {
        let observed =
            json!({"hook": hook, "harness_session": harness_session, "hook_order": order});
        let observed = event(EventKind::HookObservation, observed);
        self.store.append(writer, &[observed]).unwrap();
    }

    /// Runs `sql` on the store's database, past the store.
    fn sql(&self, sql: &str) {
        rusqlite::Connection::open(self.home.store())
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }
}

/// A node whose store holds `subagents` foreground subagents' reports.
fn many_reported(subagents: usize) -> Held {
    let held = Held::new();
    let calls: Vec<String> = (0..subagents).map(|n| format!("c{n}")).collect();
    let made: Vec<&str> = calls.iter().map(String::as_str).collect();
    let mut lines = vec![agent_calls("s", &made)];
    for (n, call) in calls.iter().enumerate() {
        let agent = format!("a{n}");
        lines.push(report("s", call, &agent));
        let subagent = format!("s/subagents/agent-{agent}.jsonl");
        held.ingest(&subagent, &[reply("s", Some(&agent))]);
    }
    held.ingest("s.jsonl", &lines);

    held
}

/// Whether `done` failed for a row of the store that does not read.
fn corrupt<T>(done: &Result<T, IngestError>) -> bool {
    matches!(done, Err(IngestError::Store(StoreError::Corrupt { .. })))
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
fn a_run_end_is_recorded_once_the_next_call_finds_the_very_same_one() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();

    let waits = held.call(&mut tracker, "s", &mut OsEntropy).unwrap();
    assert_eq!((waits, held.ends()), (true, vec![]));
    let waits = held.call(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!((waits, held.ends().len()), (false, 1));
}

#[test]
fn a_run_that_gains_a_line_between_two_calls_is_ended_at_it_by_the_next() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();

    held.call(&mut tracker, "s", &mut OsEntropy).unwrap();
    held.ingest(SUBAGENT, &vec![reply("s", Some("a")); 2]);
    held.call(&mut tracker, "s", &mut OsEntropy).unwrap();
    assert_eq!(held.ends(), []);
    held.call(&mut tracker, "s", &mut OsEntropy).unwrap();

    let ended: Vec<u64> = held.ends().iter().map(|e| e.last.seq.get()).collect();
    assert_eq!(ended, [2]);
}

#[test]
fn a_run_is_not_ended_by_its_report_at_the_message_that_continues_it() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();
    let message = json!({"type": "user", "sessionId": "s", "agentId": "a",
        "message": {"content": "go on"}});
    let continued = json!({"type": "user", "sessionId": "s",
        "toolUseResult": {"resumedAgentId": "a"},
        "message": {"content": [{"type": "tool_result", "tool_use_id": "m"}]}});

    held.call(&mut tracker, "s", &mut OsEntropy).unwrap();
    // The message reaches the subagent's transcript before the tool
    // result that says so reaches its parent's.
    held.ingest(SUBAGENT, &[reply("s", Some("a")), message]);
    held.call(&mut tracker, "s", &mut OsEntropy).unwrap();
    let lines = [agent_calls("s", &["c"]), report("s", "c", "a"), continued];
    held.ingest("s.jsonl", &lines);
    for _ in 0..3 {
        held.call(&mut tracker, "s", &mut OsEntropy).unwrap();
    }

    assert_eq!(held.ends(), []);
}

#[test]
fn recording_one_harness_session_s_run_ends_reads_none_of_another_s_events() {
    let mut held = Held::reported();
    held.ingest_reported("t");
    let mut tracker = Tracker::default();

    let count = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!((count, tracker.cost().events_read), (1, 3));
}

#[test]
fn a_harness_session_asked_for_later_is_read_then() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();

    let before = held.record(&mut tracker, "other", &mut OsEntropy).unwrap();
    let after = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!((before, after), (0, 1));
}

#[test]
fn a_harness_session_not_asked_for_is_not_ended_from_part_of_its_logs() {
    // The writer of `s` goes on into `t`, whose end it holds; `t`'s own
    // writer holds a later start, so `t` has not ended.
    let mut held = Held::new();
    let writer = held.ingest("s.jsonl", &[reply("s", None), reply("t", None)]);
    held.observe(writer, "SessionEnd", "t", 1);
    let resumed = held.ingest("t.jsonl", &[reply("t", None)]);
    held.observe(resumed, "SessionStart", "t", 2);
    let mut tracker = Tracker::default();

    let part = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    let both = BTreeSet::from(["s", "t"].map(str::to_owned));
    let whole = tracker
        .record(&mut held.store, &held.node, &both, &mut OsEntropy, &|| {
            false
        })
        .unwrap();

    assert_eq!((part, whole), (0, false), "none is recorded, none waits");
}

#[test]
fn an_observation_parinn_ingest_recorded_in_the_device_seat_counts_too() {
    // The run's own log says its harness session ended; `parinn ingest`
    // took the observation of its resumption, and then of its next end.
    let mut held = Held::new();
    let main = held.ingest("s.jsonl", &[reply("s", None)]);
    held.observe(main, "SessionStart", "s", 1);
    held.observe(main, "SessionEnd", "s", 2);
    let device = held.node.device_writer();
    held.observe(device, "SessionStart", "s", 3);
    let mut tracker = Tracker::default();

    let resumed = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    held.observe(device, "SessionEnd", "s", 4);
    let ended = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!((resumed, ended), (0, 1), "{:?}", held.ends());
    assert_eq!(held.ends()[0].cause, Cause::HarnessSessionEnd);
}

#[test]
fn a_record_parses_only_what_bears_on_an_end_of_a_device_seat() {
    let mut held = Held::reported();
    held.ingest_reported("t");
    let device = held.node.device_writer();
    let mut tracker = Tracker::default();

    // The first record reads the whole log, the next what it gained.
    for harness_session in ["s", "t"] {
        let content = json!({"event": at(1, 1).to_string(), "tool_use_id": "c"});
        let other = event(EventKind::CompletionEvent, content);
        held.store.append(device, &[other]).unwrap();
        held.sql(
            "UPDATE events SET content = 'x' \
             WHERE kind IN ('certificate_record', 'completion_event')",
        );

        let count = held.record(&mut tracker, harness_session, &mut OsEntropy);

        assert_eq!(count.unwrap(), 1, "{harness_session}");
    }
}

#[test]
fn a_run_seat_ingest_starts_later_is_read() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    let first = tracker.cost();

    // An MCP server goes on with the main run in a run seat of its own,
    // and starts one for a second subagent.
    let mut seats = RunSeats::default();
    let lines = [
        agent_calls("s", &["c"]),
        report("s", "c", "a"),
        agent_calls("s", &["d"]),
        report("s", "d", "b"),
    ];
    let main = held.ingest_live("s.jsonl", &lines, &mut seats);
    let transcript = "s/subagents/agent-b.jsonl";
    let subagent = held.ingest_live(transcript, &[reply("s", Some("b"))], &mut seats);
    let count = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!(count, 1);
    assert_eq!(tracker.cost().events_read, first.events_read + 3);
    let end = held.ends()[1];
    let ended_by = end.ended_by.map(|line| line.writer);
    assert_eq!((end.last.writer, ended_by), (subagent, Some(main)));
}

#[test]
fn a_peer_s_runs_and_run_ends_are_no_part_of_this_node_s() {
    let mut peer = Held::reported();
    peer.record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();
    let mut held = Held::new();
    held.take(&peer);
    let mut tracker = Tracker::default();

    let count = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!((count, tracker.cost()), (0, Cost::default()));
    assert_eq!(held.ends(), []);
    assert_eq!(held.logs(), []);
    held.change_identity();
    assert_eq!(held.ends(), []);
    assert_eq!(held.logs(), []);
}

#[test]
fn a_node_identity_change_leaves_the_spans_and_their_run_ends_as_they_were() {
    let mut held = Held::reported();
    held.record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();
    let before = held.spans().unwrap();
    let closed: Vec<bool> = before.spans.iter().map(|s| s.closed).collect();
    assert_eq!(closed, [true, false, true]);

    held.change_identity();
    let again = held.record(&mut Tracker::default(), "s", &mut OsEntropy);

    assert_eq!(held.spans().unwrap(), before);
    assert_eq!(again.unwrap(), 0, "the replaced key's device seat holds it");
}

#[test]
fn a_harness_session_goes_on_under_the_device_key_that_replaced_another() {
    let mut held = Held::reported();
    let mut tracker = Tracker::default();
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    held.change_identity();
    let mut seats = RunSeats::default();
    let lines = [
        agent_calls("s", &["c"]),
        report("s", "c", "a"),
        agent_calls("s", &["d"]),
        report("s", "d", "b"),
    ];
    held.ingest_live("s.jsonl", &lines, &mut seats);
    let subagent = "s/subagents/agent-b.jsonl";
    held.ingest_live(subagent, &[reply("s", Some("b"))], &mut seats);

    let reported = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();
    let open: Vec<String> = held
        .spans()
        .unwrap()
        .spans
        .iter()
        .filter(|s| !s.closed)
        .map(|s| s.run.name())
        .collect();
    held.ingest_live(subagent, &vec![reply("s", Some("b")); 2], &mut seats);
    let again = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!((reported, held.ends().len()), (1, 2));
    assert_eq!(open, ["s"]);
    assert_eq!(again, 0, "the report already ended the run");
}

#[test]
fn a_peer_s_or_a_forged_device_seat_s_run_ends_close_no_span() {
    let mut held = Held::reported();
    held.record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();
    let before = held.spans().unwrap();
    let open = before.spans.iter().find(|s| !s.closed).unwrap();
    let last = Address::new(open.writer, open.to);
    let mut peer = Held::new();
    let end = end(last, Cause::HarnessSessionEnd, None).content();
    peer.store
        .append(peer.node.device_writer(), &[event(EventKind::RunEnd, end)])
        .unwrap();

    held.take(&peer);
    assert_eq!(held.spans().unwrap(), before);

    // The signature of the replaced key's device seat holds no longer, so
    // nothing shows its runs and run ends to be this node's.
    let replaced = held.node.device_writer();
    held.change_identity();
    assert_eq!(held.ends().len(), 1);
    let room = peer.node.personal_room();
    held.sql(&format!(
        "UPDATE seats SET certificate = json_set(certificate, '$.room', '{room}') \
         WHERE writer = '{replaced}'"
    ));
    assert_eq!(held.ends(), []);
    assert_eq!(held.spans().unwrap(), Read::default());
}

#[test]
fn a_call_costs_what_the_logs_gained_and_the_runs_changed_or_whose_end_waits() {
    let mut held = Held::new();
    let main = held.ingest_reported("s");
    let mut tracker = Tracker::default();
    let mut cost = |held: &mut Held| {
        held.call(&mut tracker, "s", &mut OsEntropy).unwrap();
        let cost = tracker.cost();
        (cost.events_read, cost.runs_weighed)
    };

    // The main run gains a line before each call but the first. The
    // subagent's end waits for the second, and is looked at no more.
    let mut costs = vec![cost(&mut held)];
    for number in 3..6 {
        let gained = line_event(number, &reply("s", None));
        held.store.append(main, &[gained]).unwrap();
        costs.push(cost(&mut held));
    }

    assert_eq!(costs, [(3, 2), (4, 4), (5, 5), (6, 6)]);
    assert_eq!(cost(&mut held), (6, 6), "nothing gained, nothing done");
}

#[test]
fn a_read_that_fails_part_way_goes_on_from_what_it_took() {
    let mut held = Held::new();
    let main = held.ingest_reported("s");
    let more: Vec<NewEvent> = (3..=300)
        .map(|n| line_event(n, &reply("s", None)))
        .collect();
    held.store.append(main, &more).unwrap();
    held.sql("UPDATE events SET provenance = provenance || '?' WHERE seq = 300");
    let mut tracker = Tracker::default();

    let failed = held.record(&mut tracker, "s", &mut OsEntropy);

    assert!(corrupt(&failed), "{failed:?}");
    assert_eq!(tracker.cost().events_read, 299, "all before it");
    held.sql("UPDATE events SET provenance = rtrim(provenance, '?') WHERE seq = 300");
    assert_eq!(held.record(&mut tracker, "s", &mut OsEntropy).unwrap(), 1);
    assert_eq!(tracker.cost().events_read, 301, "each event once");
}

#[test]
fn a_log_that_does_not_read_fails_the_spans_and_the_record_of_run_ends() {
    let mut held = Held::reported();
    held.sql("UPDATE events SET provenance = provenance || '?' WHERE kind = 'transcript_line'");
    let mut tracker = Tracker::default();

    let listed = held.spans();
    let failed = held.record(&mut tracker, "s", &mut OsEntropy);

    assert!(corrupt(&listed), "{listed:?}");
    assert!(corrupt(&failed), "{failed:?}");
    held.sql("UPDATE events SET provenance = rtrim(provenance, '?')");
    assert_eq!(held.record(&mut tracker, "s", &mut OsEntropy).unwrap(), 1);
}

#[test]
fn a_store_that_cannot_list_its_runs_fails_the_record_until_it_can() {
    let mut held = Held::reported();
    held.sql("UPDATE ingested_runs SET writer = writer || '?'");
    let mut tracker = Tracker::default();

    let failed = held.record(&mut tracker, "s", &mut OsEntropy);

    assert!(corrupt(&failed), "{failed:?}");
    held.sql("UPDATE ingested_runs SET writer = rtrim(writer, '?')");
    assert_eq!(held.record(&mut tracker, "s", &mut OsEntropy).unwrap(), 1);
}

#[test]
fn run_ends_that_do_not_read_from_the_device_seat_fail_the_record_until_they_do() {
    let mut held = Held::reported();
    held.ingest_reported("t");
    let device = held.node.device_writer();
    let mut tracker = Tracker::default();

    // The first record reads that log by kind, the next one by pages.
    for harness_session in ["s", "t"] {
        let unread = event(EventKind::RunEnd, json!({}));
        held.store.append(device, &[unread]).unwrap();
        held.sql("UPDATE events SET provenance = provenance || '?' WHERE kind = 'run_end'");

        let failed = held.record(&mut tracker, harness_session, &mut OsEntropy);

        assert!(corrupt(&failed), "{failed:?}");
        held.sql("UPDATE events SET provenance = rtrim(provenance, '?')");
        let recorded = held.record(&mut tracker, harness_session, &mut OsEntropy);
        assert_eq!(recorded.unwrap(), 1);
    }
    assert_eq!(tracker.take_unread(), 2, "each once");
}

#[test]
fn a_device_seat_whose_first_event_does_not_read_fails_the_record_until_it_does() {
    let mut held = Held::reported();
    held.sql("UPDATE events SET provenance = provenance || '?' WHERE kind = 'key_event'");
    let mut tracker = Tracker::default();

    let failed = held.record(&mut tracker, "s", &mut OsEntropy);

    assert!(corrupt(&failed), "{failed:?}");
    held.sql("UPDATE events SET provenance = rtrim(provenance, '?')");
    assert_eq!(held.record(&mut tracker, "s", &mut OsEntropy).unwrap(), 1);
}

#[test]
fn a_run_end_whose_key_cannot_be_drawn_is_not_recorded() {
    struct Dry;
    impl Entropy for Dry {
        fn fill<'b>(&mut self, _: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], KeyError> {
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
    let waits = held.call(&mut tracker, "s", &mut OsEntropy).unwrap();
    assert_eq!((waits, held.ends().len()), (false, 1), "at once");
}

#[test]
fn run_ends_a_store_refuses_are_recorded_by_the_next_call() {
    let mut held = many_reported(150);
    // The append fails part way: after the first hundred are in.
    held.sql(
        "CREATE TRIGGER refuse BEFORE INSERT ON events WHEN NEW.kind = 'run_end' \
         AND (SELECT count(*) FROM events WHERE kind = 'run_end') >= 100 \
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    );
    let mut tracker = Tracker::default();

    let failed = held.record(&mut tracker, "s", &mut OsEntropy);

    assert!(matches!(failed, Err(IngestError::Store(_))), "{failed:?}");
    assert_eq!(held.ends().len(), 100);
    held.sql("DROP TRIGGER refuse");
    let waits = held.call(&mut tracker, "s", &mut OsEntropy).unwrap();
    let closed: BTreeSet<Address> = held.ends().iter().map(|e| e.last).collect();
    assert_eq!((waits, held.ends().len(), closed.len()), (false, 150, 150));
}

#[test]
fn a_recorded_run_end_that_does_not_read_is_counted_once() {
    let mut held = Held::reported();
    let device = held.node.device_writer();
    let unread = event(EventKind::RunEnd, json!({"cause": "background_end"}));
    held.store.append(device, &[unread]).unwrap();
    let mut tracker = Tracker::default();

    let count = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!(count, 1);
    assert_eq!(
        recorded(&held.store, &held.keys(), &|| false)
            .unwrap()
            .unread,
        1
    );
    assert_eq!((tracker.take_unread(), tracker.take_unread()), (1, 0));
}

#[test]
fn a_run_end_whose_content_is_gone_is_counted_and_closes_no_span_until_recorded_anew() {
    let mut held = Held::reported();
    let open = |held: &Held| {
        let spans = held.spans().unwrap().spans;
        spans.iter().filter(|s| !s.closed).count()
    };
    held.record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();
    assert_eq!((held.ends().len(), open(&held)), (1, 1));
    let device = held.node.device_writer();
    let at = held.store.head(device).unwrap().unwrap();
    let refused = plan(&held.store, device, at, at, &Reason::Purged).unwrap();
    assert!(matches!(refused, Planned::Refused(_)), "a purge keeps it");

    held.sql("UPDATE events SET content = NULL, commitment_key = NULL WHERE kind = 'run_end'");

    let left = recorded(&held.store, &held.keys(), &|| false).unwrap();
    assert_eq!((left.ends.len(), left.unread, open(&held)), (0, 1, 2));
    let mut tracker = Tracker::default();
    assert_eq!(held.record(&mut tracker, "s", &mut OsEntropy).unwrap(), 1);
    assert_eq!((tracker.take_unread(), open(&held)), (1, 1));
}

#[test]
fn a_device_seat_whose_log_does_not_read_fails_the_read_of_run_ends() {
    let held = Held::new();
    let keys = held.keys();
    held.sql("UPDATE events SET provenance = 'x'");

    let read = recorded(&held.store, &keys, &|| false);

    assert!(corrupt(&read), "{read:?}");
}

#[test]
fn spans_read_page_by_page_are_those_of_the_whole_logs() {
    let mut held = Held::new();
    let main = held.ingest_reported("s");
    let compaction = json!({"sessionId": "s", "type": "system", "subtype": "compact_boundary"});
    let lines: Vec<NewEvent> = (3..600).map(|n| line_event(n, &compaction)).collect();
    held.store.append(main, &lines).unwrap();
    held.record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();

    let read = held.spans().unwrap();

    assert_eq!(read.spans.len(), 600);
    assert_eq!(read.spans, crate::spans::derive(&held.logs(), &held.ends()));
    assert_eq!(read.purged, 0);
}

#[test]
fn lines_parinn_ingest_takes_from_a_served_transcript_lie_between_two_spans_of_the_server_s() {
    let mut held = Held::new();
    let mut seats = RunSeats::default();
    let lines = vec![reply("s", None); 8];
    let served = held.ingest_live("s.jsonl", &lines[..3], &mut seats);
    let ingested = held.ingest("s.jsonl", &lines[..5]);
    held.ingest_live("s.jsonl", &lines, &mut seats);
    let listed = |held: &Held| -> Vec<(WriterId, u64, u64, bool)> {
        let spans = held.spans().unwrap().spans;
        let shape = |s: &Span| (s.writer, s.from.get(), s.to.get(), s.closed);
        spans.iter().map(shape).collect()
    };
    let (first, taken) = ((served, 1, 3, true), (ingested, 1, 2, true));

    assert_eq!(listed(&held), [first, taken, (served, 4, 6, false)]);

    held.observe(served, "SessionEnd", "s", 1);
    held.record(&mut Tracker::default(), "s", &mut OsEntropy)
        .unwrap();

    assert_eq!(listed(&held), [first, taken, (served, 4, 7, true)]);
}

#[test]
fn a_run_whose_transcript_was_rewritten_ends_at_the_last_line_another_server_read() {
    let mut held = Held::new();
    let mut tracker = Tracker::default();
    let mut lines = vec![reply("s", None); 10];
    lines[8] = agent_calls("s", &["c"]);
    let first = held.ingest_live("s.jsonl", &lines, &mut RunSeats::default());
    held.observe(first, "SessionEnd", "s", 1);
    held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    // It now holds four lines, the third no longer what it was, and the
    // harness session goes on under another server.
    let rewritten = [&lines[..2], &vec![agent_calls("s", &[]); 2]].concat();
    let second = held.ingest_live("s.jsonl", &rewritten, &mut RunSeats::default());
    held.observe(second, "SessionStart", "s", 2);
    let listed = |held: &Held| -> Vec<(WriterId, u64, u64, bool)> {
        let spans = held.spans().unwrap().spans;
        let shape = |s: &Span| (s.writer, s.from.get(), s.to.get(), s.closed);
        spans.iter().map(shape).collect()
    };
    let read_first = [(first, 1, 8, true), (first, 9, 11, true)];
    assert_eq!(listed(&held)[..2], read_first);
    assert_eq!(listed(&held)[2..], [(second, 1, 3, false)]);
    held.observe(second, "SessionEnd", "s", 3);
    let recorded = held.record(&mut tracker, "s", &mut OsEntropy).unwrap();

    assert_eq!(recorded, 1);
    let lasts: Vec<_> = held.ends().iter().map(|end| end.last).collect();
    let last = |writer, seq| Address::new(writer, Seq::new(seq).unwrap());
    assert_eq!(lasts, [last(first, 11), last(second, 4)]);
    assert_eq!(listed(&held)[..2], read_first);
    assert_eq!(listed(&held)[2..], [(second, 1, 4, true)]);
}

#[test]
fn each_line_a_purge_erased_is_counted_parsed_or_not() {
    let mut held = Held::new();
    let main = held.ingest_reported("s");
    let unparsed = event(EventKind::UnparsedLine, json!({"line": 3, "text": "x"}));
    held.store.append(main, &[unparsed]).unwrap();
    held.observe(main, "SessionEnd", "s", 2);
    let runs: BTreeSet<WriterId> = held.logs().iter().map(|l| l.writer).collect();
    assert_eq!(held.spans().unwrap().purged, 0);

    for writer in runs {
        held.sql(&format!(
            "UPDATE events SET content = NULL, commitment_key = NULL WHERE writer = '{writer}'"
        ));
    }

    // Three lines that parsed and one that did not; an observation that
    // a purge erased is no line.
    assert_eq!(held.spans().unwrap().purged, 4);
}

#[test]
fn spans_rest_on_the_record_alone_not_on_the_runs_ingest_keeps() {
    let held = Held::reported();
    let kept = held.spans().unwrap();
    assert_eq!(kept.spans.len(), 3);

    held.sql("DELETE FROM ingested_runs");

    assert_eq!(held.spans().unwrap(), kept);
}

#[test]
fn a_store_that_cannot_list_its_seats_fails_the_spans_and_the_record_after_an_identity_change() {
    let mut held = Held::reported();
    held.change_identity();
    let keys = held.keys();
    held.sql("UPDATE seats SET certificate = certificate || '?'");
    let mut tracker = Tracker::default();

    let listed = spans(&held.store, &keys, &[], None, &|| false);
    let failed = held.record(&mut tracker, "s", &mut OsEntropy);

    assert!(listed.is_err(), "{listed:?}");
    assert!(corrupt(&failed), "{failed:?}");
    held.sql("UPDATE seats SET certificate = rtrim(certificate, '?')");
    assert_eq!(held.record(&mut tracker, "s", &mut OsEntropy).unwrap(), 1);
}

#[test]
fn a_stored_typed_line_starts_a_user_turn_only_as_its_provenance_says() {
    let line = json!({"type": "user", "sessionId": "s", "promptSource": "sdk",
        "message": {"content": "hi"}});
    for (provenance, turn) in [
        (Provenance::User, Turn::User),
        (Provenance::HarnessText, Turn::Typed),
    ] {
        let mut held = Held::new();
        let main = held.ingest_reported("s");
        let typed = NewEvent {
            provenance,
            ..line_event(3, &line)
        };
        held.store.append(main, &[typed]).unwrap();

        let logs = held.logs();

        let log = logs.iter().find(|l| l.writer == main).unwrap();
        assert_eq!(log.events.last().unwrap().1.turn, Some(turn));
    }
}

#[test]
fn a_resumed_harness_session_is_not_ended() {
    let logs = [
        log(1, vec![line(None, 1), observed(false, 2)]),
        log(2, vec![observed(true, 3), line(None, 2)]),
        log(3, vec![within("t", observed(false, 4))]),
    ];

    assert_eq!(due(&logs, &[]), []);
}

#[test]
fn a_log_passed_over_is_read_on_from_the_later_of_what_was_taken_and_passed() {
    let mut index = Index::default();
    let seq = |seq| Seq::new(seq).unwrap();

    index.take(writer(1), seq(5), Marks::default());
    index.passed(writer(1), seq(3));
    assert_eq!(index.read(writer(1)), 5);
    index.passed(writer(1), seq(7));

    assert_eq!(index.read(writer(1)), 7);
}

#[test]
fn a_writer_that_names_no_run_keeps_only_what_bears_on_an_end() {
    let mut index = Index::default();
    let report = unnamed(reports(None, 2, "c", "a"));

    for (seq, marks) in [(1, observed(false, 1)), (2, Marks::default()), (3, report)] {
        index.take(writer(1), Seq::new(seq).unwrap(), marks);
    }

    assert_eq!(index.writers[&writer(1)].unnamed.len(), 1);
}
