//! Run ends (LMK-01): the structural events the MCP server records in
//! the device seat, each naming the address at which a run's last span
//! closes, and why. A subagent's run ends at its report, or at the
//! background-end line naming it while neither it nor a run below it
//! runs a call in the background (REC-29), so an interim one ends
//! nothing; every run of a harness session ends with that harness session.
//!
//! Which report, continuation or background-end line of a run is later,
//! and whether a call still ran when a background-end line was written,
//! is read from the instants the lines' timestamps name (LMK-01), so it
//! does not depend on which read saw them; a line with none orders first.
//! `seq` alone orders events (REC-12), and no `seq` order spans the
//! writers of a subagent and its parent, so the stamps are the only order
//! between their lines. They decide only where a span closes, and nothing
//! trusted follows from it: a wrong stamp closes a run early, or leaves it
//! open until its harness session ends.

use std::collections::{BTreeMap, BTreeSet};

use administration::node::Node;
use administration::origin::{KeySet, is_device_seat};
use key::random::{Entropy, draw};
use key::signing::PublicKey;
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, Seq, WriterId};
use serde_json::{Value, json};
use store::{NewEvent, Store, StoreError, Stored};

use crate::IngestError;
use crate::event_marks::Marks;
use crate::run::RunKey;
use crate::run_graph::{Graph, Held};
#[cfg(test)]
use crate::spans::Log;
use crate::spans::{Span, Spans, WriterSpans};

/// Why a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// A subagent's report reached its parent's transcript.
    SubagentResult,
    /// The background-end line naming it did.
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
    /// The line of its parent that ended it.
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
/// not: what [`Counter::RunEndUnread`](audit::entry::Counter) counts.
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
    unnamed: Vec<(Address, Marks)>,
    /// Its latest line number and session observation.
    latest: u64,
    observed: Option<bool>,
}

impl ReadLog {
    /// Whether its lines name a harness session not among `wanted`, as
    /// far as it was read. It is read no further until that one is asked
    /// for.
    fn skipped(&self, wanted: Option<&BTreeSet<String>>) -> bool {
        self.run
            .as_ref()
            .zip(wanted)
            .is_some_and(|(run, wanted)| !wanted.contains(&run.harness_session))
    }
}

/// The runs of each harness session, and what each writer's log said.
#[derive(Debug, Default)]
struct Index {
    writers: BTreeMap<WriterId, ReadLog>,
    sessions: BTreeMap<String, Graph>,
}

impl Index {
    /// Takes in the next event of `writer`'s log.
    fn take(&mut self, writer: WriterId, seq: Seq, marks: Marks) {
        let log = self.writers.entry(writer).or_default();
        let address = Address::new(writer, seq);
        log.read = seq.get();
        log.latest = log.latest.max(marks.line.unwrap_or(0));
        log.observed = marks.harness_session_observed.or(log.observed);
        let was = log.run.clone();
        let Some(run) = marks.run.clone().or_else(|| was.clone()) else {
            // Its line number and observation are kept above; the rest
            // of it matters only if it bears on an end.
            if marks.answer.is_some()
                || marks.ended_call.is_some()
                || !marks.subagent_calls.is_empty()
            {
                log.unnamed.push((address, marks));
            }
            return;
        };
        if let Some(was) = was.filter(|was| *was != run) {
            let session = was.harness_session.clone();
            self.sessions
                .entry(session)
                .or_default()
                .leave(&was, writer);
        }
        let graph = self
            .sessions
            .entry(run.harness_session.clone())
            .or_default();
        for (address, marks) in log.unnamed.drain(..) {
            graph.event(&run, address, &marks);
        }
        graph.event(&run, address, &marks);
        let held = Held {
            latest: log.latest,
            last: address,
            observed: log.observed,
        };
        graph.hold(&run, writer, held);
        log.run = Some(run);
    }

    /// The run ends the noted runs of the harness sessions `wanted`, or
    /// of all, call for and `closed` and `used` hold none of, in run
    /// order, and how many runs were looked at.
    fn due(&self, wanted: Option<&BTreeSet<String>>, recorded: &Ends) -> (Vec<RunEnd>, usize) {
        let graphs: Vec<&Graph> = match wanted {
            Some(wanted) => wanted.iter().filter_map(|s| self.sessions.get(s)).collect(),
            None => self.sessions.values().collect(),
        };
        let mut runs: Vec<(&RunKey, &Graph)> = graphs
            .into_iter()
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
                None if graph.ended(run) => (Cause::HarnessSessionEnd, None),
                None => continue,
            };
            if !recorded.closed.contains(&last) && closed.insert(last) {
                due.push(RunEnd {
                    last,
                    cause,
                    ended_by,
                });
            }
        }

        (due, runs.len())
    }

    /// Forgets what was noted of the harness sessions `wanted`.
    fn settle(&mut self, wanted: &BTreeSet<String>) {
        for session in wanted {
            if let Some(graph) = self.sessions.get_mut(session) {
                graph.settle();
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
    fn add(&mut self, ends: &[RunEnd]) {
        self.closed.extend(ends.iter().map(|e| e.last));
        self.used.extend(ends.iter().filter_map(|e| e.ended_by));
    }
}

#[cfg(test)]
/// The run ends the `logs` call for that `recorded` holds none of.
#[must_use]
pub fn due(logs: &[Log], recorded: &[RunEnd]) -> Vec<RunEnd> {
    let mut index = Index::default();
    for log in logs {
        for (seq, marks) in &log.events {
            index.take(log.writer, *seq, marks.clone());
        }
    }
    let mut ends = Ends::default();
    ends.add(recorded);

    index.due(None, &ends).0
}

/// What a device seat holds of run ends.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recorded {
    pub ends: Vec<RunEnd>,
    /// How many of its run ends do not read, and so are left out (I6).
    pub unread: usize,
}

/// The run ends this node's device seat, `device`, holds, in seq
/// order; no other writer's are this node's (I8).
///
/// # Errors
///
/// Fails when the store cannot be read.
pub fn recorded(store: &Store, device: WriterId) -> Result<Recorded, StoreError> {
    let mut held = Recorded::default();
    store.visit_log(device, &|kind, _| kind == EventKind::RunEnd, &mut |event| {
        let content = event.content.as_ref().ok_or(Unread("content"));
        match content.and_then(RunEnd::parse) {
            Ok(end) => held.ends.push(end),
            Err(_) => held.unread += 1,
        }
    })?;

    Ok(held)
}

/// What a read of the record's spans found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Read {
    pub spans: Vec<Span>,
    /// The transcript lines of this node's own runs a purge erased, whose
    /// marks are gone from the spans (I6).
    pub purged: usize,
}

/// The spans of the runs of this node's own in `store`, closed where
/// `ends` or a later span say, for the node whose device key is
/// `node_key`. It holds one page of one writer's log at a time, and what
/// it keeps is the spans (LMK-01).
///
/// # Errors
///
/// Fails when the store cannot be read.
pub fn spans(store: &Store, node_key: &PublicKey, ends: &[RunEnd]) -> Result<Read, StoreError> {
    let mut spans = Spans::new(ends);
    let mut named = Vec::new();
    let mut purged = 0;
    // What one writer's line says bears on another's spans, and a
    // writer's first lines are of the run its first naming line names.
    for writer in own_runs(store, node_key)? {
        let mut first = None;
        visit(store, writer, &mut |event| {
            purged += usize::from(
                event.content.is_none() && event.link.header.kind == EventKind::TranscriptLine,
            );
            let (_, marks) = marked(event);
            spans.note(&marks);
            first = first.take().or(marks.run);
        })?;
        named.extend(first.map(|run| (writer, run)));
    }
    for (writer, run) in named {
        let mut read = WriterSpans::new(writer, run);
        visit(store, writer, &mut |event| {
            let (seq, marks) = marked(event);
            spans.take(&mut read, seq, &marks);
        })?;
        spans.finish(read);
    }

    Ok(Read {
        spans: spans.arranged(),
        purged,
    })
}

/// Hands each event of `writer`'s log to `take`, in seq order.
fn visit(store: &Store, writer: WriterId, take: &mut dyn FnMut(&Stored)) -> Result<(), StoreError> {
    let mut read = 0;
    loop {
        let events = store.events_after(writer, read, CHUNK)?;
        let Some(last) = events.last() else {
            return Ok(());
        };
        read = last.link.header.address.seq.get();
        events.iter().for_each(&mut *take);
    }
}

/// How many events one read of a writer's log takes.
const CHUNK: u32 = 256;

/// The writers of this node's own runs, by writer id; a peer's is none
/// (I8).
fn own_runs(store: &Store, node_key: &PublicKey) -> Result<Vec<WriterId>, StoreError> {
    let keys = KeySet::load(store, node_key)?;

    Ok(store
        .seats()?
        .iter()
        .filter(|s| keys.is_own_run(s))
        .map(|s| s.writer)
        .collect())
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
/// event is read once, a read asks the store only for the writers that
/// gained, and only the runs a gain can end are looked at again.
#[derive(Debug, Default)]
pub struct Tracker {
    index: Index,
    keys: Option<KeySet>,
    /// The writers found to be of a run of this node's own, and the
    /// device seats' writers: what a seat is never changes once it is one
    /// of these.
    own: BTreeSet<WriterId>,
    devices: BTreeSet<WriterId>,
    /// The writers seen to gain that are neither, so far: a seat or a
    /// certificate record not yet read may still make one a run's of this
    /// node, so they are asked again when a device seat gains (I10).
    unsettled: BTreeSet<WriterId>,
    /// The writers found to be of this node's own runs and not yet read.
    unread_own: BTreeSet<WriterId>,
    /// The writers left unread until their harness session is asked for.
    parked: BTreeMap<String, BTreeSet<WriterId>>,
    /// The store read up to, as [`Store::writers_since`] tells it.
    cursor: u64,
    recorded: Option<Ends>,
    /// The recorded run ends that did not read, until taken.
    unread: usize,
    cost: Cost,
}

/// What the tracker has done so far, which bounds what a poll costs
/// (NFR-01, NFR-05): never time, so a test can count it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cost {
    /// Writers whose logs were asked for.
    pub writers_read: usize,
    /// Events read from the logs of runs.
    pub events_read: usize,
    /// Times the node's key set was loaded.
    pub key_loads: usize,
    /// Runs looked at for an end.
    pub runs_weighed: usize,
}

impl Tracker {
    /// Takes in what each writer of this node's own runs gained whose
    /// lines name a harness session of `harness_sessions`, and what one
    /// left unread for them holds. A peer's writer is never read (I8).
    fn read(
        &mut self,
        store: &Store,
        node_key: &PublicKey,
        harness_sessions: &BTreeSet<String>,
    ) -> Result<(), StoreError> {
        let (grown, cursor) = store.writers_since(self.cursor)?;
        self.classify(store, node_key, &grown)?;
        let mut writers: BTreeSet<WriterId> =
            grown.into_iter().filter(|w| self.own.contains(w)).collect();
        writers.extend(&self.unread_own);
        for session in harness_sessions {
            writers.extend(self.parked.get(session).into_iter().flatten());
        }
        for writer in writers {
            self.read_writer(store, writer, harness_sessions)?;
        }
        for session in harness_sessions {
            self.parked.remove(session);
        }
        // Only now, so a failed read asks for the same writers again.
        self.unread_own.clear();
        self.cursor = cursor;

        Ok(())
    }

    /// Finds out which writers of `grown`, and, once a device seat
    /// gained, which of those still unsettled, are of this node's own
    /// runs. The key set is loaded once, then only reads what its device
    /// seat gained, unless a device seat is new.
    fn classify(
        &mut self,
        store: &Store,
        node_key: &PublicKey,
        grown: &[WriterId],
    ) -> Result<(), StoreError> {
        let mut device_gained = grown.iter().any(|w| self.devices.contains(w));
        let mut seats = Vec::new();
        for writer in grown {
            if self.own.contains(writer) || self.devices.contains(writer) {
                continue;
            }
            let seat = store.seat(*writer)?;
            device_gained |= seat.as_ref().is_some_and(is_device_seat);
            seats.push((*writer, seat));
        }
        let new_device = seats
            .iter()
            .any(|(_, s)| s.as_ref().is_some_and(is_device_seat));
        if device_gained {
            for writer in self.unsettled.iter().filter(|w| !grown.contains(w)) {
                seats.push((*writer, store.seat(*writer)?));
            }
        }
        if seats.is_empty() {
            return Ok(());
        }
        let keys = match self.keys.take() {
            Some(mut keys) if !new_device => {
                keys.refresh(store)?;
                keys
            }
            _ => {
                self.cost.key_loads += 1;
                KeySet::load(store, node_key)?
            }
        };
        for (writer, seat) in seats {
            match seat {
                Some(seat) if is_device_seat(&seat) => {
                    self.devices.insert(writer);
                }
                Some(seat) if keys.is_own_run(&seat) => {
                    self.own.insert(writer);
                    self.unread_own.insert(writer);
                }
                _ => {
                    self.unsettled.insert(writer);
                    continue;
                }
            }
            self.unsettled.remove(&writer);
        }
        self.keys = Some(keys);

        Ok(())
    }

    fn read_writer(
        &mut self,
        store: &Store,
        writer: WriterId,
        harness_sessions: &BTreeSet<String>,
    ) -> Result<(), StoreError> {
        self.cost.writers_read += 1;
        loop {
            let log = self.index.writers.entry(writer).or_default();
            if let Some(run) = log
                .run
                .as_ref()
                .filter(|_| log.skipped(Some(harness_sessions)))
            {
                let session = run.harness_session.clone();
                self.parked.entry(session).or_default().insert(writer);
                return Ok(());
            }
            let events = store.events_after(writer, log.read, CHUNK)?;
            if events.is_empty() {
                return Ok(());
            }
            for event in &events {
                let (seq, marks) = marked(event);
                self.cost.events_read += 1;
                self.index.take(writer, seq, marks);
                let log = self.index.writers.entry(writer).or_default();
                if log.skipped(Some(harness_sessions)) {
                    break;
                }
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

    /// Records in the device seat of `node` each run end the runs of the
    /// harness sessions `harness_sessions` call for and the record holds
    /// none of; how many it recorded.
    ///
    /// # Errors
    ///
    /// Fails when the store does, or no key can be drawn.
    pub fn record(
        &mut self,
        store: &mut Store,
        node: &Node,
        harness_sessions: &BTreeSet<String>,
        entropy: &mut dyn Entropy,
    ) -> Result<usize, IngestError> {
        let device = node.device_writer();
        self.read(store, &node.device().public(), harness_sessions)?;
        let held = match self.recorded.take() {
            Some(held) => held,
            None => {
                let held = recorded(store, device)?;
                self.unread += held.unread;
                let mut ends = Ends::default();
                ends.add(&held.ends);
                ends
            }
        };
        let held = self.recorded.insert(held);
        let (ends, weighed) = self.index.due(Some(harness_sessions), held);
        self.cost.runs_weighed += weighed;
        // The store appends a hundred events to a transaction, so each
        // hundred is taken as recorded once it is in.
        for ends in ends.chunks(100) {
            let events = ends
                .iter()
                .map(|end| {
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
            store.append(device, &events)?;
            held.add(ends);
        }
        // Only now, so a failed record looks at them again.
        self.index.settle(harness_sessions);

        Ok(ends.len())
    }
}

#[cfg(test)]
mod tests;
