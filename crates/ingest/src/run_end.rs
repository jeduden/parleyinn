//! Run ends (LMK-01): the structural events the MCP server records in
//! the device seat, each naming the address at which a run's last span
//! closes, and why. A subagent's run ends at its report, or at the
//! background-end line naming it while neither it nor a run below it
//! runs a call in the background (REC-29), so an interim one ends
//! nothing; every run of a harness session ends with the session.
//!
//! Whether a call still ran when a background-end line was written is
//! read from the two lines' timestamps, so it does not depend on which
//! read saw them.

use std::collections::{BTreeMap, BTreeSet};

use administration::origin::is_device_seat;
use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, Seq, WriterId};
use serde_json::{Value, json};
use store::{NewEvent, Store, StoreError};

use crate::IngestError;
use crate::line_facts::{Answer, Facts};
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
    SessionEnd,
}

impl Cause {
    /// The cause's name in a run end.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SubagentResult => "subagent_result",
            Self::BackgroundEnd => "background_end",
            Self::SessionEnd => "harness_session_end",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        [Self::SubagentResult, Self::BackgroundEnd, Self::SessionEnd]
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
    /// The line of its parent that reports it.
    pub report: Option<Address>,
}

impl RunEnd {
    /// The run end's content.
    #[must_use]
    pub fn content(&self) -> Value {
        let mut content = json!({"last": self.last.to_string(), "cause": self.cause.as_str()});
        if let Some(report) = self.report {
            content["report"] = json!(report.to_string());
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
            report: address("report"),
        })
    }
}

/// A line of a parent's run that reports a subagent's run, or continues
/// it.
struct Mention<'l> {
    address: Address,
    facts: &'l Facts,
}

impl<'l> Mention<'l> {
    fn order(&self) -> (Option<&'l str>, Option<u64>, Address) {
        (self.facts.at.as_deref(), self.facts.line, self.address)
    }
}

/// What the logs say of each run.
#[derive(Default)]
struct Runs<'l> {
    /// Each run's last event: that of its writer holding its latest
    /// line.
    heads: BTreeMap<RunKey, (u64, Address)>,
    /// The harness sessions whose main run's latest session observation
    /// is an end observation.
    ended_sessions: BTreeSet<String>,
    /// The run each call that started or continued a subagent names.
    called: BTreeMap<&'l str, RunKey>,
    /// Each run's calls run in the background, with when each was
    /// answered.
    background: BTreeMap<RunKey, Vec<(&'l str, Option<&'l str>)>>,
    /// Each run's subagent runs.
    children: BTreeMap<RunKey, BTreeSet<RunKey>>,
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

        runs
    }

    fn writer(&mut self, log: &'l Log) {
        let Some(mut run) = log.events.iter().find_map(|(_, f)| f.run.clone()) else {
            return;
        };
        let (mut latest, mut observed) = (0, None);
        let mut head = None;
        for (seq, facts) in &log.events {
            let address = Address::new(log.writer, *seq);
            if let Some(named) = &facts.run {
                run = named.clone();
            }
            latest = latest.max(facts.line.unwrap_or(0));
            observed = facts.session_observed.or(observed);
            head = Some(address);
            self.event(&run, address, facts);
        }
        let Some(head) = head else {
            return;
        };
        let newer = self
            .heads
            .get(&run)
            .is_none_or(|(line, at)| (*line, *at) < (latest, head));
        if !newer {
            return;
        }
        self.heads.insert(run.clone(), (latest, head));
        if run.agent_id.is_none() {
            if observed == Some(false) {
                self.ended_sessions.insert(run.harness_session);
            } else {
                self.ended_sessions.remove(&run.harness_session);
            }
        }
    }

    fn event(&mut self, run: &RunKey, address: Address, facts: &'l Facts) {
        let mention = Mention { address, facts };
        if let Some(call) = &facts.ended_call {
            self.completions.entry(call).or_default().push(mention);
        }
        let child = |agent: &str| RunKey {
            agent_id: Some(agent.to_owned()),
            harness_session: run.harness_session.clone(),
        };
        let mention = Mention { address, facts };
        match &facts.answer {
            Some(Answer::Report { agent }) => {
                let child = child(agent);
                self.children
                    .entry(run.clone())
                    .or_default()
                    .insert(child.clone());
                self.reports.entry(child).or_default().push(mention);
            }
            Some(Answer::Started {
                call,
                agent,
                continued,
            }) => {
                let child = child(agent);
                self.children
                    .entry(run.clone())
                    .or_default()
                    .insert(child.clone());
                self.called.insert(call, child.clone());
                self.background
                    .entry(run.clone())
                    .or_default()
                    .push((call, facts.at.as_deref()));
                if *continued {
                    self.continuations.entry(child).or_default().push(mention);
                }
            }
            Some(Answer::Background { call }) => self
                .background
                .entry(run.clone())
                .or_default()
                .push((call, facts.at.as_deref())),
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
                        .any(|end| end.facts.at.as_deref() <= at)
            });

        open || self
            .children
            .get(run)
            .into_iter()
            .flatten()
            .any(|child| self.running(child, at, seen))
    }

    /// The line that ends the subagent's run `run`, the latest one that
    /// ends it and that no continuation follows, and why.
    fn report(&self, run: &RunKey) -> Option<(Address, Cause)> {
        let continued = self
            .continuations
            .get(run)
            .into_iter()
            .flatten()
            .map(Mention::order)
            .max();
        let foreground = self
            .reports
            .get(run)
            .into_iter()
            .flatten()
            .map(|m| (m.order(), Cause::SubagentResult));
        let background = self
            .called
            .iter()
            .filter(|(_, child)| *child == run)
            .flat_map(|(call, _)| self.completions.get(call).into_iter().flatten())
            .filter(|m| !self.running(run, m.facts.at.as_deref(), &mut BTreeSet::new()))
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
    let mut lasts: BTreeSet<Address> = recorded.iter().map(|e| e.last).collect();
    let reported: BTreeSet<Address> = recorded.iter().filter_map(|e| e.report).collect();
    let mut due = Vec::new();
    for (run, (_, head)) in &runs.heads {
        let report = run
            .agent_id
            .is_some()
            .then(|| runs.report(run))
            .flatten()
            .filter(|(at, _)| !reported.contains(at));
        let ended = runs.ended_sessions.contains(&run.harness_session);
        let (cause, report) = match report {
            Some((at, cause)) => (cause, Some(at)),
            None if ended => (Cause::SessionEnd, None),
            None => continue,
        };
        if lasts.insert(*head) {
            due.push(RunEnd {
                last: *head,
                cause,
                report,
            });
        }
    }

    due
}

/// The run ends the device seats of `store` hold, in writer and seq
/// order.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub fn recorded(store: &Store) -> Result<Vec<RunEnd>, StoreError> {
    let mut ends = Vec::new();
    for seat in store.seats()?.iter().filter(|s| is_device_seat(s)) {
        store.visit_log(
            seat.writer,
            &|kind, _| kind == EventKind::RunEnd,
            &mut |event| ends.extend(event.content.as_ref().and_then(RunEnd::parse)),
        )?;
    }

    Ok(ends)
}

/// Every run's writer's log in `store`: each seat's but a device seat's.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub fn logs(store: &Store) -> Result<Vec<Log>, StoreError> {
    let mut tracked = Tracker::default();
    tracked.read(store, None)?;

    Ok(tracked.logs())
}

/// One writer's log as far as it was read.
#[derive(Debug, Default)]
struct Cursor {
    events: Vec<(Seq, Facts)>,
    /// Its lines name a harness session not asked for.
    skipped: bool,
}

/// What the MCP server has read of the record to record run ends, so
/// each event is read once.
#[derive(Debug, Default)]
pub struct Tracker {
    writers: BTreeMap<WriterId, Cursor>,
    recorded: Option<Vec<RunEnd>>,
}

impl Tracker {
    /// Reads what each run's writer gained: all of them, or those whose
    /// lines name a harness session of `sessions`.
    fn read(
        &mut self,
        store: &Store,
        sessions: Option<&BTreeSet<String>>,
    ) -> Result<(), StoreError> {
        for seat in store.seats()?.iter().filter(|s| !is_device_seat(s)) {
            let cursor = self.writers.entry(seat.writer).or_default();
            while !cursor.skipped {
                let next = cursor
                    .events
                    .last()
                    .map_or(Some(Seq::FIRST), |(s, _)| s.next());
                let Some(next) = next else {
                    break;
                };
                let Some(event) = store.event(Address::new(seat.writer, next))? else {
                    break;
                };
                let facts = Facts::of(event.link.header.kind, event.content.as_ref());
                cursor.skipped = facts
                    .run
                    .as_ref()
                    .zip(sessions)
                    .is_some_and(|(run, wanted)| !wanted.contains(&run.harness_session));
                cursor.events.push((next, facts));
            }
        }

        Ok(())
    }

    fn logs(&self) -> Vec<Log> {
        self.writers
            .iter()
            .filter(|(_, c)| !c.skipped)
            .map(|(writer, c)| Log {
                writer: *writer,
                events: c.events.clone(),
            })
            .collect()
    }

    /// Records in `device`, the device seat's writer, each run end the
    /// runs of the harness sessions `sessions` call for and the record
    /// holds none of; how many it recorded.
    ///
    /// # Errors
    ///
    /// Fails when the store does, or no key can be drawn.
    pub fn record(
        &mut self,
        store: &mut Store,
        device: WriterId,
        sessions: &BTreeSet<String>,
        entropy: &mut dyn Entropy,
    ) -> Result<usize, IngestError> {
        self.read(store, Some(sessions))?;
        let held = match self.recorded.take() {
            Some(held) => held,
            None => recorded(store)?,
        };
        let logs = self.logs();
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
