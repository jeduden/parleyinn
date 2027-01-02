//! Run ends (LMK-01): the structural events the MCP server records in
//! the device seat, each naming the address at which a run's last span
//! closes, and why. Every run of a harness session ends with it. A
//! subagent's run ends before, by the last tool result that names its
//! agent id (REC-02): at that line when it is the subagent's report, else
//! at the last background-end line naming that result's call. Where the
//! run, or a run below it that no other run continued since, holds a call
//! run in the background (REC-29), that line may be an interim one, which
//! ends nothing (ASM-25), so the run ends only once no call of these runs
//! still runs in the background, a background-end line naming each, and
//! the last turn of each is over. The end of a subagent that another run
//! continued is reported to that run, so none above waits for it.
//!
//! The record's structure alone tells which is last. A call continues a
//! subagent by naming its agent id again (ASM-24), so its report or start
//! comes before each continuation, whichever run's log holds the two. The
//! lines of one run's transcript follow each other by their transcript
//! generation and then their number, whichever of the run's writers holds
//! them, and nothing orders the lines of two runs (REC-12). So a run that
//! two runs each continued ends only with its harness session, as does one
//! that two calls report or start and none continued: which of them ran it
//! cannot be told.

use std::collections::{BTreeMap, BTreeSet};

use administration::node::Node;
use administration::origin::{DeviceKeys, is_device_seat};
use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, Seq, WriterId};
use serde_json::{Value, json};
use store::{NewEvent, Store, StoreError, Stored, StoredSeat};

use crate::event_marks::{LinePlace, Marks, Turn};
use crate::run::RunKey;
use crate::run_graph::{Graph, LogEnd, Place};
#[cfg(test)]
use crate::spans::Log;
use crate::spans::{Span, Spans, WriterSpans};
use crate::{IngestError, in_time};

/// Why a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// A subagent's report reached its parent's transcript.
    SubagentResult,
    /// The background-end line naming it reached the transcript of the run
    /// that started or continued it.
    BackgroundEnd,
    /// Its harness session ended.
    HarnessSessionEnd,
}

impl Cause {
    /// The cause's name in a run end.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SubagentResult => "subagent_result",
            Self::BackgroundEnd => "background_end",
            Self::HarnessSessionEnd => "harness_session_end",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        [
            Self::SubagentResult,
            Self::BackgroundEnd,
            Self::HarnessSessionEnd,
        ]
        .into_iter()
        .find(|c| c.as_str() == name)
    }
}

/// One run end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunEnd {
    /// The run's last event.
    pub last: Address,
    pub cause: Cause,
    /// The line that ended it.
    pub ended_by: Option<Address>,
}

impl RunEnd {
    /// The run end's content.
    #[must_use]
    pub fn content(&self) -> Value {
        let mut content = json!({"last": self.last.to_string(), "cause": self.cause.as_str()});
        if let Some(ended_by) = self.ended_by {
            content["ended_by"] = json!(ended_by.to_string());
        }
        content
    }

    /// The run end the stored event `event`, one of that kind, records.
    fn of(event: &Stored) -> Result<Self, Unread> {
        let content = event.content.as_ref().ok_or(Unread("content"))?;

        Self::parse(content)
    }

    /// The run end `content` records.
    ///
    /// # Errors
    ///
    /// Fails on content that is no run end, naming the field.
    pub fn parse(content: &Value) -> Result<Self, Unread> {
        let address = |key: &str| {
            content[key]
                .as_str()
                .and_then(|a| Address::parse(a).ok())
                .map(|(address, _)| address)
        };

        let ended_by = match content.get("ended_by") {
            Some(_) => Some(address("ended_by").ok_or(Unread("ended_by"))?),
            None => None,
        };

        Ok(Self {
            last: address("last").ok_or(Unread("last"))?,
            cause: content["cause"]
                .as_str()
                .and_then(Cause::parse)
                .ok_or(Unread("cause"))?,
            ended_by,
        })
    }
}

/// A recorded run end that does not read, by the part of it that does
/// not: what the counter `run_end_unread` counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unread(pub &'static str);

impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the run end's {} does not read", self.0)
    }
}

impl std::error::Error for Unread {}

/// What one writer's log has said so far.
#[derive(Debug, Default)]
struct ReadLog {
    /// The seq of the last event taken in.
    read: u64,
    /// The run its latest line naming a run names.
    run: Option<RunKey>,
    /// Its events before the first line that names a run, which are that
    /// run's.
    unnamed: Vec<(Place, Marks)>,
    /// The place of its last line, or of one before it that stands later:
    /// a run seat may hold its run's lines from two transcripts.
    reached: LinePlace,
    /// Its last `user` or `assistant` line of that run, and whether that
    /// is a turn end.
    turn: Option<(Place, bool)>,
}

/// The runs of each harness session, and what each writer's log said.
#[derive(Debug, Default)]
pub(crate) struct Index {
    writers: BTreeMap<WriterId, ReadLog>,
    harness_sessions: BTreeMap<String, Graph>,
}

impl Index {
    /// What the `logs` say.
    #[cfg(test)]
    pub(crate) fn of(logs: &[Log]) -> Self {
        let mut index = Self::default();
        for log in logs {
            for (seq, marks) in &log.events {
                index.take(log.writer, *seq, marks.clone());
            }
        }

        index
    }

    /// The seq of the last event taken in of `writer`'s log, 0 for none.
    fn read(&self, writer: WriterId) -> u64 {
        self.writers.get(&writer).map_or(0, |log| log.read)
    }

    /// Takes `writer`'s log as read up to `seq`, whatever was left out.
    fn passed(&mut self, writer: WriterId, seq: Seq) {
        let log = self.writers.entry(writer).or_default();
        log.read = log.read.max(seq.get());
    }

    /// The lines that end a subagent, as the logs alone tell.
    pub(crate) fn subagent_ends(&self) -> impl Iterator<Item = Address> {
        self.harness_sessions
            .values()
            .flat_map(Graph::subagent_ends)
    }

    /// The calls that continued a subagent.
    pub(crate) fn continuing(&self) -> impl Iterator<Item = &String> {
        self.harness_sessions.values().flat_map(Graph::continuing)
    }

    /// Takes in the next event of `writer`'s log.
    pub(crate) fn take(&mut self, writer: WriterId, seq: Seq, marks: Marks) {
        let log = self.writers.entry(writer).or_default();
        log.read = seq.get();
        log.reached = log.reached.max(marks.line.unwrap_or_default());
        let place = (log.reached, Address::new(writer, seq));
        // It is of the harness session it names, whatever run the log's
        // lines name.
        if let Some(observed) = &marks.harness_session_observed {
            let harness_session = observed.harness_session.clone();
            self.harness_sessions
                .entry(harness_session)
                .or_default()
                .observed(observed);
        }
        let left = log
            .run
            .take_if(|was| marks.run.as_ref().is_some_and(|run| run != was));
        if let Some(left) = left {
            log.turn = None;
            let harness_session = left.harness_session.clone();
            let graph = self.harness_sessions.entry(harness_session).or_default();
            graph.leave(&left, writer);
        }
        if let Some(over) = marks.turn_end {
            log.turn = Some((place, over));
        }
        let Some(run) = marks.run.clone().or_else(|| log.run.clone()) else {
            // What it says of the log is kept above; the rest of it
            // matters only if it bears on an end.
            if marks.answer.is_some()
                || marks.ended_call.is_some()
                || marks.turn == Some(Turn::Tool)
                || !marks.subagent_calls.is_empty()
            {
                log.unnamed.push((place, marks));
            }
            return;
        };
        let graph = self
            .harness_sessions
            .entry(run.harness_session.clone())
            .or_default();
        for (place, marks) in log.unnamed.drain(..) {
            graph.event(&run, place, &marks);
        }
        graph.event(&run, place, &marks);
        let end = LogEnd {
            last: place,
            turn: log.turn,
        };
        graph.hold(&run, writer, end);
        log.run = Some(run);
    }

    /// The run ends the noted runs of the harness sessions `wanted` call
    /// for and `recorded` holds none of, each with its run, in run order,
    /// and how many runs were looked at. A harness session not `wanted` is
    /// left out even where a writer's lines moved to it: its other writers
    /// were not read, so an end would rest on part of its logs.
    fn due(&self, wanted: &BTreeSet<String>, recorded: &Ends) -> (Vec<(RunKey, RunEnd)>, usize) {
        let mut runs: Vec<(&RunKey, &Graph)> = wanted
            .iter()
            .filter_map(|harness_session| self.harness_sessions.get(harness_session))
            .flat_map(|graph| graph.changed().map(move |run| (run, graph)))
            .collect();
        runs.sort_by_key(|(run, _)| *run);
        let mut closed = BTreeSet::new();
        let mut due = Vec::new();
        for (run, graph) in &runs {
            let Some(last) = graph.last(run) else {
                continue;
            };
            let ending = run
                .agent_id
                .is_some()
                .then(|| graph.ended_by(run))
                .flatten()
                .filter(|(at, _)| !recorded.used.contains(at));
            let (cause, ended_by) = match ending {
                Some((at, cause)) => (cause, Some(at)),
                None if graph.ended() => (Cause::HarnessSessionEnd, None),
                None => continue,
            };
            if !recorded.closed.contains(&last) && closed.insert(last) {
                let end = RunEnd {
                    last,
                    cause,
                    ended_by,
                };
                due.push(((*run).clone(), end));
            }
        }

        (due, runs.len())
    }

    /// Forgets what was noted of the harness sessions `wanted`, but the
    /// runs whose end is among those `waiting`.
    fn settle(&mut self, wanted: &BTreeSet<String>, waiting: &BTreeMap<RunKey, RunEnd>) {
        for harness_session in wanted {
            if let Some(graph) = self.harness_sessions.get_mut(harness_session) {
                graph.settle(|run| waiting.contains_key(run));
            }
        }
    }
}

/// What the recorded run ends name.
#[derive(Debug, Default)]
struct Ends {
    /// Each run's last event they close.
    closed: BTreeSet<Address>,
    /// Each line they name as having ended a run.
    used: BTreeSet<Address>,
}

impl Ends {
    fn add(&mut self, end: RunEnd) {
        self.closed.insert(end.last);
        self.used.extend(end.ended_by);
    }
}

#[cfg(test)]
/// The run ends the `logs` call for that `recorded` holds none of.
#[must_use]
pub fn due(logs: &[Log], recorded: &[RunEnd]) -> Vec<RunEnd> {
    let index = Index::of(logs);
    let mut ends = Ends::default();
    recorded.iter().for_each(|end| ends.add(*end));
    let all = index.harness_sessions.keys().cloned().collect();
    let (due, _) = index.due(&all, &ends);

    due.into_iter().map(|(_, end)| end).collect()
}

/// What the device seats of a node hold of run ends.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recorded {
    pub ends: Vec<RunEnd>,
    /// How many of its run ends do not read, and so are left out (I6).
    pub unread: usize,
}

/// The run ends the device seats of this node's `keys` hold, each
/// seat's in seq order; no other writer's are this node's (I8).
///
/// # Errors
///
/// Fails when the store cannot be read, or the deadline has `passed`,
/// which is looked at before each page.
pub fn recorded(
    store: &Store,
    keys: &DeviceKeys,
    passed: &dyn Fn() -> bool,
) -> Result<Recorded, IngestError> {
    let mut held = Recorded::default();
    let keep = |kind, _: &Provenance| kind == EventKind::RunEnd;
    for device in keys.device_writers() {
        visit(
            store,
            device,
            &keep,
            passed,
            &mut |event| match RunEnd::of(&event) {
                Ok(end) => held.ends.push(end),
                Err(_) => held.unread += 1,
            },
        )?;
    }

    Ok(held)
}

/// What a read of the record's spans found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Read {
    pub spans: Vec<Span>,
    /// The transcript lines a purge erased of the runs recorded under
    /// this node's device key or one it replaced (REC-24), whose marks are
    /// gone from the spans (I6).
    pub purged: usize,
}

/// The spans of the runs recorded in `store` under this node's device key
/// or one it replaced, `keys` (REC-24), closed where `ends` or a later
/// span say. It holds one event of one writer's log at a time, and keeps
/// of them only the spans and which runs and calls start, continue and
/// end one another (LMK-01). With `only`, it reads no other writer's log,
/// so these must be every writer of each harness session they are of.
///
/// # Errors
///
/// Fails when the store cannot be read, or the deadline has `passed`,
/// which is looked at before each page.
pub fn spans(
    store: &Store,
    keys: &DeviceKeys,
    ends: &[RunEnd],
    only: Option<&BTreeSet<WriterId>>,
    passed: &dyn Fn() -> bool,
) -> Result<Read, IngestError> {
    let mut index = Index::default();
    let mut named = Vec::new();
    let mut purged = 0;
    // What one writer's line says bears on another's spans, and a
    // writer's first lines are of the run its first naming line names.
    let among = |writer| only.is_none_or(|only| only.contains(&writer));
    for writer in run_writers(store, keys, &among)? {
        let mut first = None;
        visit(store, writer, &|_, _| true, passed, &mut |event| {
            purged += usize::from(purged_line(&event));
            let (seq, marks) = marked(&event);
            first = first.take().or_else(|| marks.run.clone());
            index.take(writer, seq, marks);
        })?;
        named.extend(first.map(|run| (writer, run)));
    }
    let mut spans = Spans::new(&index, ends);
    drop(index);
    for (writer, run) in named {
        let mut read = WriterSpans::new(writer, run);
        visit(store, writer, &|_, _| true, passed, &mut |event| {
            let (seq, marks) = marked(&event);
            spans.take(&mut read, seq, &marks);
        })?;
        spans.finish(read);
    }

    Ok(Read {
        spans: spans.arranged(),
        purged,
    })
}

/// Whether the stored event is a transcript line, parsed or not, whose
/// content a purge erased.
fn purged_line(event: &Stored) -> bool {
    let kind = event.link.header.kind;

    event.content.is_none() && matches!(kind, EventKind::TranscriptLine | EventKind::UnparsedLine)
}

/// How many events one read of a writer's log takes.
const PAGE: u32 = 256;

/// Hands the events `keep` takes of the next page of `writer`'s log after
/// seq `after`, 0 for its start, to `take`, in seq order; the seq of the
/// page's last event, none past the log's end. It fails once the deadline
/// has `passed` before the page.
fn page(
    store: &Store,
    (writer, after): (WriterId, u64),
    keep: &dyn Fn(EventKind, &Provenance) -> bool,
    passed: &dyn Fn() -> bool,
    take: &mut dyn FnMut(Stored),
) -> Result<Option<Seq>, IngestError> {
    in_time(passed)?;

    Ok(store.visit_page(writer, after, PAGE, keep, take)?)
}

/// Hands every event of `writer`'s log that `keep` takes to `take`, a
/// [`page`] at a time.
fn visit(
    store: &Store,
    writer: WriterId,
    keep: &dyn Fn(EventKind, &Provenance) -> bool,
    passed: &dyn Fn() -> bool,
    take: &mut dyn FnMut(Stored),
) -> Result<(), IngestError> {
    let mut read = 0;
    while let Some(last) = page(store, (writer, read), keep, passed, take)? {
        read = last.get();
    }

    Ok(())
}

/// The writers of the runs recorded under this node's device key or one
/// it replaced (REC-24), by writer id; a peer's is none (I8). The spans
/// are derived from them, so they come from the seats and the device
/// keys, never from [`Store::ingested_runs`], which is no part of the
/// record (I10).
///
/// Only the seats of the writers `among` takes are looked at, as a
/// signature takes longer to check than the rest.
pub(crate) fn run_writers(
    store: &Store,
    keys: &DeviceKeys,
    among: &dyn Fn(WriterId) -> bool,
) -> Result<Vec<WriterId>, StoreError> {
    let records_a_run = |seat: &StoredSeat| {
        among(seat.writer)
            && !is_device_seat(seat)
            && (keys.certified(seat) || keys.certified_by_replaced_key(seat))
    };

    Ok(store
        .seats()?
        .iter()
        .filter(|seat| records_a_run(seat))
        .map(|seat| seat.writer)
        .collect())
}

/// The writers of the device seats of `node`: its device key's, then
/// those of the keys that key replaced (REC-24). Only a log that opens
/// with a node identity change has any such, so only then is every seat
/// in the store looked at.
fn device_writers(store: &Store, node: &Node) -> Result<Vec<WriterId>, StoreError> {
    let own = node.device_writer();
    let first = store.event(Address::new(own, Seq::FIRST))?;
    if first.is_none_or(|first| first.link.header.kind != EventKind::NodeIdentityChange) {
        return Ok(vec![own]);
    }
    let keys = DeviceKeys::load(store, &node.device().public())?;

    Ok(keys.device_writers().collect())
}

/// What the stored event says, at its seq.
fn marked(event: &Stored) -> (Seq, Marks) {
    let header = &event.link.header;

    (
        header.address.seq,
        Marks::of(header.kind, event.content.as_ref()).under(&header.provenance),
    )
}

/// What the MCP server keeps of the record to record run ends, so each
/// event of its harness sessions' runs and of the node's device seats is
/// read once, no other run's is read, and only the runs a gain can end,
/// or whose end waits, are looked at again.
#[derive(Debug, Default)]
pub struct Tracker {
    index: Index,
    /// The writers of the node's device seats: its device key's, then
    /// those of the keys that key replaced (REC-24).
    devices: Vec<WriterId>,
    /// What the run ends they hold name.
    recorded: Ends,
    /// The run ends the last call found and did not record, by run: the
    /// next one records each it finds again.
    found: BTreeMap<RunKey, RunEnd>,
    /// The recorded run ends that did not read, until taken.
    unread: usize,
    cost: Cost,
}

/// What the tracker has done so far, which bounds what a poll costs:
/// never time, so a test can count it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cost {
    /// Events read from the logs of runs.
    pub events_read: usize,
    /// Runs looked at for an end.
    pub runs_weighed: usize,
}

impl Tracker {
    /// Takes in what each writer of the runs of `harness_sessions` and
    /// each device seat of `node` gained, and reads no other log; a read
    /// that fails part way keeps what it took.
    ///
    /// [`Store::ingested_runs`] only decides which logs this look reads;
    /// it names no peer's (I8), and ingest adds a writer to it before the
    /// writer's first event. No derived artifact rests on it (I10): a run
    /// end found here becomes an event of the device seat's log, recorded
    /// once, and every rebuild reads it from there ([`recorded`]) and never
    /// asks this table again.
    fn read(
        &mut self,
        store: &Store,
        node: &Node,
        harness_sessions: &BTreeSet<String>,
        passed: &dyn Fn() -> bool,
    ) -> Result<(), IngestError> {
        for run in store.ingested_runs()? {
            if !harness_sessions.contains(&run.harness_session) {
                continue;
            }
            let mut take = |tracker: &mut Self, _: &Stored| tracker.cost.events_read += 1;
            self.read_log(store, run.writer, &|_, _| true, &mut take, passed)?;
        }

        self.read_devices(store, node, passed)
    }

    /// Takes in what each device seat of `node` gained: the run ends, and
    /// the start and end observations that `parinn ingest` recorded
    /// (REC-19). Nearly every event of a device seat is neither, and no
    /// other is parsed.
    fn read_devices(
        &mut self,
        store: &Store,
        node: &Node,
        passed: &dyn Fn() -> bool,
    ) -> Result<(), IngestError> {
        if self.devices.first() != Some(&node.device_writer()) {
            self.devices = device_writers(store, node)?;
        }
        for device in self.devices.clone() {
            self.read_log(
                store,
                device,
                &|kind, _| matches!(kind, EventKind::HookObservation | EventKind::RunEnd),
                &mut |tracker, event| tracker.take_run_end(event),
                passed,
            )?;
        }

        Ok(())
    }

    /// Takes in what `writer`'s log gained of the events `keep` takes, a
    /// page at a time, handing each to `take` too. The deadline is looked
    /// at before each page, and the next call goes on from the last one
    /// taken in.
    fn read_log(
        &mut self,
        store: &Store,
        writer: WriterId,
        keep: &dyn Fn(EventKind, &Provenance) -> bool,
        take: &mut dyn FnMut(&mut Self, &Stored),
        passed: &dyn Fn() -> bool,
    ) -> Result<(), IngestError> {
        loop {
            let after = (writer, self.index.read(writer));
            let last = page(store, after, keep, passed, &mut |event| {
                let (seq, marks) = marked(&event);
                self.index.take(writer, seq, marks);
                take(self, &event);
            })?;
            let Some(last) = last else {
                return Ok(());
            };
            self.index.passed(writer, last);
        }
    }

    /// Takes in what the device seat's `event` names, if it is a run end.
    fn take_run_end(&mut self, event: &Stored) {
        if event.link.header.kind == EventKind::RunEnd {
            match RunEnd::of(event) {
                Ok(end) => self.recorded.add(end),
                Err(_) => self.unread += 1,
            }
        }
    }

    /// What the tracker has done so far.
    #[must_use]
    pub fn cost(&self) -> Cost {
        self.cost
    }

    /// How many recorded run ends did not read since the last call, for
    /// the caller to count (I6).
    pub fn take_unread(&mut self) -> usize {
        std::mem::take(&mut self.unread)
    }

    /// Looks for the run ends that the runs of `harness_sessions` call for
    /// and the record does not hold, and records in the device seat of
    /// `node` each one the last call found too: the very same last event,
    /// cause and line. The caller reads every transcript before each call,
    /// so the run then gained nothing in a read that began after the line
    /// ending it was taken in, and its last event is its last, whatever
    /// other runs gained. Whether a run end waits for the next call.
    ///
    /// # Errors
    ///
    /// Fails when the store does, no key can be drawn, or the deadline has
    /// `passed`; the next call goes on from what this one read.
    pub fn record(
        &mut self,
        store: &mut Store,
        node: &Node,
        harness_sessions: &BTreeSet<String>,
        entropy: &mut dyn Entropy,
        passed: &dyn Fn() -> bool,
    ) -> Result<bool, IngestError> {
        self.read(store, node, harness_sessions, passed)?;
        let (due, weighed) = self.index.due(harness_sessions, &self.recorded);
        self.cost.runs_weighed += weighed;
        let (again, first): (Vec<_>, Vec<_>) = due
            .into_iter()
            .partition(|(run, end)| self.found.get(run) == Some(end));
        // The store appends a hundred events to a transaction; the next
        // read takes in those that are in.
        for ends in again.chunks(100) {
            in_time(passed)?;
            let events = ends
                .iter()
                .map(|(_, end)| {
                    Ok(NewEvent {
                        kind: EventKind::RunEnd,
                        provenance: Provenance::Structural,
                        content: end.content(),
                        commitment_key: CommitmentKey::from_bytes(
                            draw(entropy).map_err(IngestError::Key)?,
                        ),
                        transcript_timestamp: None,
                    })
                })
                .collect::<Result<Vec<_>, IngestError>>()?;
            store.append(node.device_writer(), &events)?;
        }
        // Only now, so what a failed append leaves out is found again.
        self.found = first.into_iter().collect();
        self.index.settle(harness_sessions, &self.found);

        Ok(!self.found.is_empty())
    }
}

#[cfg(test)]
pub(crate) mod tests;
