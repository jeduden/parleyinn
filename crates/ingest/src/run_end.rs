//! Run ends (LMK-01): the structural events the MCP server records in
//! the device seat, each naming the address at which a run's last span
//! closes, and why. A subagent's run ends at its report, or at the
//! background-end line naming it while neither it nor a run below it
//! runs a call in the background (REC-29), so an interim one ends
//! nothing; every run of a harness session ends with that harness session.
//!
//! Which report, continuation or background-end line of a run is later,
//! and whether a call still ran when a background-end line was written,
//! is read from the lines' timestamps (LMK-01), so it does not depend on
//! which read saw them; a line with none orders first. REC-12 orders events by `seq` alone, and no `seq` order
//! spans the writers of a subagent and its parent, so the stamps are the
//! only order between them. They decide only where a span closes, and
//! nothing trusted follows from it: a wrong stamp closes a run early, or
//! leaves it open until its harness session ends.

use std::collections::{BTreeMap, BTreeSet};

use administration::node::Node;
use administration::origin::KeySet;
use key::random::{Entropy, draw};
use key::signing::PublicKey;
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, Seq, WriterId};
use serde_json::{Value, json};
use store::{NewEvent, Store, StoreError};

use crate::IngestError;
use crate::event_marks::{Answer, Marks};
use crate::run::RunKey;
use crate::spans::Log;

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
    #[must_use]
    pub fn parse(content: &Value) -> Option<Self> {
        let address = |key: &str| {
            content[key]
                .as_str()
                .and_then(|a| Address::parse(a).ok())
                .map(|(address, _)| address)
        };

        Some(Self {
            last: address("last")?,
            cause: Cause::parse(content["cause"].as_str()?)?,
            ended_by: address("ended_by"),
        })
    }
}

/// A line of a parent's run that reports a subagent's run, or continues
/// it.
struct Mention<'l> {
    address: Address,
    marks: &'l Marks,
}

impl<'l> Mention<'l> {
    fn order(&self) -> (Option<&'l str>, Option<u64>, Address) {
        (self.marks.at.as_deref(), self.marks.line, self.address)
    }
}

/// What the logs say of each run.
#[derive(Default)]
struct Runs<'l> {
    /// Each run's last event: that of its writer holding its latest
    /// line.
    lasts: BTreeMap<RunKey, (u64, Address)>,
    /// The harness sessions whose main run's latest session observation
    /// is an end observation.
    ended_harness_sessions: BTreeSet<String>,
    /// The run each call that started or continued a subagent names, and
    /// whether it continued it.
    called: BTreeMap<&'l str, (RunKey, bool)>,
    /// `called` by the subagent's run, so each run finds its own calls.
    calls_of: BTreeMap<RunKey, Vec<(&'l str, bool)>>,
    /// The calls whose tool results claim each subagent's run by its
    /// agent id (REC-02).
    claims: BTreeMap<RunKey, BTreeSet<&'l str>>,
    /// Each run's calls run in the background, with when each was
    /// answered.
    background: BTreeMap<RunKey, Vec<(&'l str, Option<&'l str>)>>,
    /// Each run's subagent runs.
    subagent_runs: BTreeMap<RunKey, BTreeSet<RunKey>>,
    /// Each background-end line, by the call it ends.
    completions: BTreeMap<&'l str, Vec<Mention<'l>>>,
    /// Each foreground report of a subagent's run.
    reports: BTreeMap<RunKey, Vec<Mention<'l>>>,
    /// Each continuation of a subagent's run.
    continuations: BTreeMap<RunKey, Vec<Mention<'l>>>,
}

impl<'l> Runs<'l> {
    fn of(logs: &'l [Log]) -> Self {
        let mut runs = Self::default();
        for log in logs {
            runs.writer(log);
        }
        for (call, (subagent, continued)) in &runs.called {
            runs.calls_of
                .entry(subagent.clone())
                .or_default()
                .push((call, *continued));
        }

        runs
    }

    fn writer(&mut self, log: &'l Log) {
        let named = log.events.iter().find_map(|(_, f)| f.run.clone());
        let (Some(mut run), Some((seq, _))) = (named, log.events.last()) else {
            return;
        };
        let last = Address::new(log.writer, *seq);
        let (mut latest, mut observed) = (0, None);
        for (seq, marks) in &log.events {
            if let Some(named) = &marks.run {
                run = named.clone();
            }
            latest = latest.max(marks.line.unwrap_or(0));
            observed = marks.harness_session_observed.or(observed);
            self.event(&run, Address::new(log.writer, *seq), marks);
        }
        let newer = self
            .lasts
            .get(&run)
            .is_none_or(|(line, at)| (*line, *at) < (latest, last));
        if !newer {
            return;
        }
        self.lasts.insert(run.clone(), (latest, last));
        if run.agent_id.is_none() {
            if observed == Some(false) {
                self.ended_harness_sessions.insert(run.harness_session);
            } else {
                self.ended_harness_sessions.remove(&run.harness_session);
            }
        }
    }

    fn event(&mut self, run: &RunKey, address: Address, marks: &'l Marks) {
        let mention = Mention { address, marks };
        if let Some(call) = &marks.ended_call {
            self.completions.entry(call).or_default().push(mention);
        }
        let subagent = |agent: &str| RunKey {
            agent_id: Some(agent.to_owned()),
            harness_session: run.harness_session.clone(),
        };
        let mention = Mention { address, marks };
        match &marks.answer {
            Some(Answer::Report { call, agent }) => {
                let subagent = subagent(agent);
                self.claims
                    .entry(subagent.clone())
                    .or_default()
                    .insert(call);
                self.subagent_runs
                    .entry(run.clone())
                    .or_default()
                    .insert(subagent.clone());
                self.reports.entry(subagent).or_default().push(mention);
            }
            Some(Answer::Started {
                call,
                agent,
                continued,
            }) => {
                let subagent = subagent(agent);
                self.subagent_runs
                    .entry(run.clone())
                    .or_default()
                    .insert(subagent.clone());
                self.called.insert(call, (subagent.clone(), *continued));
                self.background
                    .entry(run.clone())
                    .or_default()
                    .push((call, marks.at.as_deref()));
                if *continued {
                    self.continuations
                        .entry(subagent)
                        .or_default()
                        .push(mention);
                } else {
                    self.claims.entry(subagent).or_default().insert(call);
                }
            }
            Some(Answer::Background { call }) => self
                .background
                .entry(run.clone())
                .or_default()
                .push((call, marks.at.as_deref())),
            None => {}
        }
    }

    /// Whether `run`, or a run below it, ran a call in the background at
    /// `at`. A run is seen once, however the record links them.
    fn running(&self, run: &RunKey, at: Option<&str>, seen: &mut BTreeSet<RunKey>) -> bool {
        if !seen.insert(run.clone()) {
            return false;
        }
        let open = self
            .background
            .get(run)
            .into_iter()
            .flatten()
            .any(|(call, made)| {
                *made <= at
                    && !self
                        .completions
                        .get(call)
                        .into_iter()
                        .flatten()
                        .any(|end| end.marks.at.as_deref() <= at)
            });

        open || self
            .subagent_runs
            .get(run)
            .into_iter()
            .flatten()
            .any(|subagent| self.running(subagent, at, seen))
    }

    /// The line that ends the subagent's run `run`, the latest one that
    /// ends it and that no continuation follows, and why. When two calls
    /// claim its agent id, neither one's result or background-end line
    /// ends it, as which run each names cannot be told (REC-02); a
    /// continuation's still does.
    fn ended_by(&self, run: &RunKey) -> Option<(Address, Cause)> {
        let continued = self
            .continuations
            .get(run)
            .into_iter()
            .flatten()
            .map(Mention::order)
            .max();
        let claimed_twice = self.claims.get(run).is_some_and(|c| c.len() > 1);
        let foreground = self
            .reports
            .get(run)
            .into_iter()
            .flatten()
            .filter(|_| !claimed_twice)
            .map(|m| (m.order(), Cause::SubagentResult));
        let background = self
            .calls_of
            .get(run)
            .into_iter()
            .flatten()
            .filter(|(_, continued)| *continued || !claimed_twice)
            .flat_map(|(call, _)| self.completions.get(call).into_iter().flatten())
            .filter(|m| !self.running(run, m.marks.at.as_deref(), &mut BTreeSet::new()))
            .map(|m| (m.order(), Cause::BackgroundEnd));

        foreground
            .chain(background)
            .filter(|(order, _)| continued.is_none_or(|c| c < *order))
            .max_by_key(|(order, _)| *order)
            .map(|((_, _, address), cause)| (address, cause))
    }
}

/// The run ends the `logs` call for that `recorded` holds none of.
#[must_use]
pub fn due(logs: &[Log], recorded: &[RunEnd]) -> Vec<RunEnd> {
    let runs = Runs::of(logs);
    let mut closed: BTreeSet<Address> = recorded.iter().map(|e| e.last).collect();
    let used: BTreeSet<Address> = recorded.iter().filter_map(|e| e.ended_by).collect();
    let mut due = Vec::new();
    for (run, (_, last)) in &runs.lasts {
        let ending = run
            .agent_id
            .is_some()
            .then(|| runs.ended_by(run))
            .flatten()
            .filter(|(at, _)| !used.contains(at));
        let ended = runs.ended_harness_sessions.contains(&run.harness_session);
        let (cause, ended_by) = match ending {
            Some((at, cause)) => (cause, Some(at)),
            None if ended => (Cause::HarnessSessionEnd, None),
            None => continue,
        };
        if closed.insert(*last) {
            due.push(RunEnd {
                last: *last,
                cause,
                ended_by,
            });
        }
    }

    due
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
    store.visit_log(
        device,
        &|kind, _| kind == EventKind::RunEnd,
        &mut |event| match event.content.as_ref().and_then(RunEnd::parse) {
            Some(end) => held.ends.push(end),
            None => held.unread += 1,
        },
    )?;

    Ok(held)
}

/// The log of each writer of this node's own runs in `store`, for the
/// node whose device key is `node_key`.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub fn logs(store: &Store, node_key: &PublicKey) -> Result<Vec<Log>, StoreError> {
    let mut tracked = Tracker::default();
    tracked.read(store, node_key, None)?;

    Ok(tracked.logs(None))
}

/// One writer's log as far as it was read.
#[derive(Debug, Default)]
struct ReadLog {
    events: Vec<(Seq, Marks)>,
    /// The harness session its latest line naming a run names.
    harness_session: Option<String>,
}

impl ReadLog {
    /// Whether its lines name a harness session not among `wanted`, as
    /// far as it was read. It is read no further until that one is asked
    /// for.
    fn skipped(&self, wanted: Option<&BTreeSet<String>>) -> bool {
        self.harness_session
            .as_ref()
            .zip(wanted)
            .is_some_and(|(session, wanted)| !wanted.contains(session))
    }
}

/// What the MCP server has read of the record to record run ends, so
/// each event is read once.
#[derive(Debug, Default)]
pub struct Tracker {
    writers: BTreeMap<WriterId, ReadLog>,
    recorded: Option<Vec<RunEnd>>,
    /// The recorded run ends that did not read, until taken.
    unread: usize,
}

impl Tracker {
    /// Reads what each writer of this node's own runs gained: all of
    /// them, or those whose lines name a harness session of
    /// `harness_sessions`. A peer's writer is never read (I8).
    fn read(
        &mut self,
        store: &Store,
        node_key: &PublicKey,
        harness_sessions: Option<&BTreeSet<String>>,
    ) -> Result<(), StoreError> {
        let keys = KeySet::load(store, node_key)?;
        for seat in store.seats()?.iter().filter(|s| keys.is_own_run(s)) {
            let read_log = self.writers.entry(seat.writer).or_default();
            while let Some(next) = read_log
                .events
                .last()
                .map_or(Some(Seq::FIRST), |(s, _)| s.next())
                .filter(|_| !read_log.skipped(harness_sessions))
            {
                let Some(event) = store.event(Address::new(seat.writer, next))? else {
                    break;
                };
                let marks = Marks::of(event.link.header.kind, event.content.as_ref());
                if let Some(run) = &marks.run {
                    read_log.harness_session = Some(run.harness_session.clone());
                }
                read_log.events.push((next, marks));
            }
        }

        Ok(())
    }

    fn logs(&self, harness_sessions: Option<&BTreeSet<String>>) -> Vec<Log> {
        self.writers
            .iter()
            .filter(|(_, c)| !c.skipped(harness_sessions))
            .map(|(writer, c)| Log {
                writer: *writer,
                events: c.events.clone(),
            })
            .collect()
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
        self.read(store, &node.device().public(), Some(harness_sessions))?;
        let held = match self.recorded.take() {
            Some(held) => held,
            None => {
                let held = recorded(store, device)?;
                self.unread += held.unread;
                held.ends
            }
        };
        let logs = self.logs(Some(harness_sessions));
        let held = self.recorded.insert(held);
        let ends = due(&logs, held);
        if ends.is_empty() {
            return Ok(0);
        }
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
        held.extend(&ends);

        Ok(ends.len())
    }
}

#[cfg(test)]
mod tests;
