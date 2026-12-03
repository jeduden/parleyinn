//! The tree a planned check's result is bound to (REC-27, LANE-05): its
//! commit's tree only when the record proves it clean. Exactly one
//! worktree match before its call and exactly one after it, matched by
//! tool-use id to the run that recorded the call, both say `matches` for
//! that commit and tree; the record's structure shows that no other tool
//! call of any run in that worktree ran between them, a sibling
//! subagent's included; and no call run in the background may still be
//! running. Otherwise its result is `unbound`, with why, for its check
//! to be run again (ENG-42).
//!
//! The worktree matches are the hook observations this node's own
//! device seat recorded, as `parinn ingest` appends them, or one of its
//! own run seats, as live ingest does (PRV-02, PRV-08, REC-19), each
//! naming its run: its harness session's main run, as the handler reads
//! no `agent_id`, so a subagent's planned check finds no match (REC-27,
//! OQ-59). Only this node's own runs are read, witnessed or ingested,
//! and every one of them counts as in that worktree: the record holds no run's
//! resolved worktree, and resolving a session binding's `cwd` on the
//! disk now would make the binding depend on more than the writer logs
//! (I10). `make` ingests every transcript before it reads, and leaves
//! every result `unbound` while one fails to ingest or a hook
//! observation waits outside the record (ENG-42).
//!
//! Within the run that made the call, calls are ordered by their place
//! in its writer's log; a tool call with no tool result, or run in the
//! background, runs on. Nothing in the record orders a call of another
//! run against the check: transcript timestamps order no event (REC-12)
//! and can be edited as any line can. So a tool call of any other run
//! leaves the result `unbound` (ADR-2611301106). Nothing here reads a
//! clock (I10).

use std::collections::BTreeMap;

use administration::origin::KeySet;
use audit::entry::{Counter, Kind, Occurrence};
use key::signing::PublicKey;
use record::event::{EventKind, Provenance};
use record::id::{Seq, WriterId};
use serde_json::Value;
use store::{Side, Store, StoreError, WorktreeMatch, WorktreeMatchState};

use super::check_events::{CallInterval, CheckEvents};

/// What the record holds that binds a planned check's result to a tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Recorded {
    /// The worktree matches by the writer of the run they name and the
    /// tool call's tool-use id.
    pub(crate) matches: BTreeMap<(WriterId, String), Vec<WorktreeMatch>>,
    /// Every tool call, any tool's, of each of this node's own runs, by
    /// their writers.
    pub(crate) runs: BTreeMap<WriterId, Vec<CallInterval>>,
}

/// Why a planned check's result is `unbound` (REC-27, LANE-05): what the
/// record cannot prove clean. `make` reports it with the check's planned
/// command, to be run again, and counts it under
/// `result_receipt_unbound` (ENG-42, I6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unbound {
    /// The check's tool call ran in the background.
    Background,
    /// Its worktree matches do not say `matches` for the commit and tree
    /// exactly once before the call and once after it.
    NoMatch,
    /// Its run's tool calls were not read.
    RunNotRead,
    /// Another tool call of its run, by the seq of its line, ran between
    /// its worktree matches, or one of its lines is out of order. The
    /// call is named by its place, never by its tool-use id, so no
    /// transcript text reaches what `make` prints (I2).
    BesideInItsRun { call: Seq },
    /// A tool call of another run, by that run's writer, which nothing in
    /// the record orders against the check.
    AnotherRun { run: WriterId },
    /// A transcript `make` ingests first could not be ingested, so the
    /// record may lack a tool call (ENG-42).
    NotIngested,
    /// A hook observation waits outside the record, so the record may
    /// lack a tool call or a worktree match (ENG-42).
    ObservationPending,
}

impl Unbound {
    /// Why, as fixed text ParleyInn ships, for the report and the audit
    /// entry.
    pub(crate) fn detail(&self) -> &'static str {
        match self {
            Self::Background => "its tool call ran in the background",
            Self::NoMatch => {
                "its worktree matches do not say matches for the commit's tree once each side"
            }
            Self::RunNotRead => "its run's tool calls were not read",
            Self::BesideInItsRun { .. } => {
                "another tool call of its run ran between its worktree matches"
            }
            Self::AnotherRun { .. } => "a tool call of another run cannot be ordered against it",
            Self::NotIngested => {
                "a transcript could not be ingested, so the record may lack a call"
            }
            Self::ObservationPending => {
                "a hook observation is not yet in the record, so it may lack a call"
            }
        }
    }

    /// The tool call or run it names, when it names one, by structural
    /// fields alone.
    pub(crate) fn names(&self) -> Option<String> {
        match self {
            Self::BesideInItsRun { call } => Some(format!("its run's tool call at seq {call}")),
            Self::AnotherRun { run } => Some(format!("run {run}")),
            _ => None,
        }
    }

    /// Its audit entry for the check named `check`, counted under
    /// `result_receipt_unbound` (I6).
    pub(crate) fn occurrence<'a>(&self, check: &'a str) -> Occurrence<'a> {
        Occurrence::Keyed {
            kind: Kind::Rejected,
            counter: Counter::ResultReceiptUnbound,
            operation: super::make::OP,
            detail: self.detail(),
            key: check,
        }
    }
}

impl Recorded {
    /// The worktree matches `store` holds beside `runs`, the tool calls
    /// of each of this node's own runs: those of the device seat of
    /// `node_key`, while it is this node's own, and those of each run's
    /// own seat.
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be read.
    pub(crate) fn read(
        store: &Store,
        node_key: &PublicKey,
        runs: BTreeMap<WriterId, Vec<CallInterval>>,
    ) -> Result<Self, StoreError> {
        let device = KeySet::load(store, node_key)?.device_writer();
        let mut matches = BTreeMap::new();
        for seat in device.iter().chain(runs.keys()) {
            seat_worktree_matches(store, *seat, &mut matches)?;
        }

        Ok(Self { matches, runs })
    }

    /// What binds a result to a tree, each run's tool calls indexed once,
    /// so each result is decided in time logarithmic in their number.
    pub(crate) fn binding(&self) -> Binding<'_> {
        Binding {
            recorded: self,
            in_log: self
                .runs
                .iter()
                .map(|(run, calls)| (*run, InLog::new(calls)))
                .collect(),
            calling: self
                .runs
                .iter()
                .filter(|(_, calls)| !calls.is_empty())
                .map(|(run, _)| *run)
                .take(2)
                .collect(),
        }
    }
}

/// A [`Recorded`] with each run's tool calls indexed by their places in
/// its log.
#[derive(Debug)]
pub(crate) struct Binding<'a> {
    recorded: &'a Recorded,
    in_log: BTreeMap<WriterId, InLog<'a>>,
    /// The first two runs, by writer, that made a tool call: enough to
    /// name one other than any run's own.
    calling: Vec<WriterId>,
}

impl Binding<'_> {
    /// The tree `events`' result is bound to: `tree`, when the record
    /// proves it clean on `commit`'s tree `tree` as REC-27 says; why its
    /// result is `unbound` otherwise.
    pub(crate) fn tree(
        &self,
        events: &CheckEvents,
        commit: &str,
        tree: &str,
    ) -> Result<String, Unbound> {
        match self.bound(events)? {
            on if on == (commit, tree) => Ok(tree.to_owned()),
            _ => Err(Unbound::NoMatch),
        }
    }

    /// Whether the record proves `events`' result clean on a commit and
    /// tree other than `commit` and `tree`: bound there, it is no result
    /// of this commit, not even a claim (ENG-42).
    pub(crate) fn elsewhere(&self, events: &CheckEvents, commit: &str, tree: &str) -> bool {
        self.bound(events).is_ok_and(|on| on != (commit, tree))
    }

    /// The commit and tree `events`' result is bound to as REC-27 says,
    /// whichever they are: exactly one worktree match on each side, both
    /// saying `matches` for the same commit and tree, and no tool call
    /// beside it; why its result is `unbound` otherwise.
    fn bound(&self, events: &CheckEvents) -> Result<(&str, &str), Unbound> {
        let writer = events.call.writer;
        let ran = &events.ran;
        if ran.background {
            return Err(Unbound::Background);
        }
        let found = self
            .recorded
            .matches
            .get(&(writer, ran.tool_use_id.clone()))
            .ok_or(Unbound::NoMatch)?;
        let on = |side| {
            let mut on = found.iter().filter(|m| m.side == side);
            match (on.next(), on.next()) {
                (Some(m), None) if m.state == WorktreeMatchState::Matches => {
                    m.commit_id.as_deref().zip(m.tree_id.as_deref())
                }
                _ => None,
            }
        };
        let bound = on(Side::Before)
            .filter(|before| on(Side::After) == Some(*before))
            .ok_or(Unbound::NoMatch)?;
        let in_log = self.in_log.get(&writer).ok_or(Unbound::RunNotRead)?;
        if let Some(call) = in_log.beside(ran) {
            return Err(Unbound::BesideInItsRun { call });
        }
        if let Some(run) = self.calling.iter().find(|run| **run != writer) {
            return Err(Unbound::AnotherRun { run: *run });
        }

        Ok(bound)
    }
}

/// Adds to `matches` the worktree matches the hook observations of the
/// seat whose writer is `seat` record, by their run's writer and
/// tool-use id: `parinn ingest` appends them to the device seat, and
/// live ingest to the main run's run seat (REC-19).
fn seat_worktree_matches(
    store: &Store,
    seat: WriterId,
    matches: &mut BTreeMap<(WriterId, String), Vec<WorktreeMatch>>,
) -> Result<(), StoreError> {
    store.visit_log(
        seat,
        &|kind, provenance| {
            kind == EventKind::HookObservation && *provenance == Provenance::Structural
        },
        &mut |event| {
            let content = event.content.as_ref();
            for (key, found) in content.map(worktree_matches).unwrap_or_default() {
                matches.entry(key).or_default().push(found);
            }
        },
    )
}

/// The worktree match a hook observation's `content` records, by the
/// writer of the run it names and its tool-use id; none for one that
/// names no run or no tool call. A side that does not read counts as
/// `unknown` on both sides, and a state that does not read as
/// `unknown`, so neither ever binds.
fn worktree_matches(content: &Value) -> Vec<((WriterId, String), WorktreeMatch)> {
    let text = |key| content.get(key).and_then(Value::as_str);
    let (Some(run), Some(id)) = (
        text("run").and_then(|r| WriterId::parse(r).ok()),
        text("tool_use_id"),
    ) else {
        return Vec::new();
    };
    let (sides, state) = match text("side").and_then(Side::parse) {
        Some(side) => (
            vec![side],
            text("state").and_then(WorktreeMatchState::parse),
        ),
        None => (vec![Side::Before, Side::After], None),
    };

    sides
        .into_iter()
        .map(|side| {
            let found = WorktreeMatch {
                tool_use_id: id.to_owned(),
                side,
                commit_id: text("commit_id").map(str::to_owned),
                tree_id: text("tree_id").map(str::to_owned),
                state: state.unwrap_or(WorktreeMatchState::Unknown),
                agent_id: None,
            };
            ((run, id.to_owned()), found)
        })
        .collect()
}

/// The end of a tool call: the seq of the line that answered it, or
/// never while it runs on: run in the background, not answered, or
/// answered at or before its own line, as no answer can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum End {
    At(Seq),
    Never,
}

impl End {
    fn of(call: &CallInterval) -> Self {
        match call.answered {
            Some(at) if !call.background && at > call.called => Self::At(at),
            _ => Self::Never,
        }
    }
}

/// One run's tool calls by their places in its log: each one's line,
/// tool-use id and end, in the order of their lines, with the latest end
/// of the calls up to each and the line of a call that ends then.
#[derive(Debug)]
struct InLog<'a> {
    calls: Vec<(Seq, &'a str, End)>,
    latest: Vec<(End, Seq)>,
}

impl<'a> InLog<'a> {
    fn new(calls: &'a [CallInterval]) -> Self {
        let mut calls: Vec<_> = calls
            .iter()
            .map(|c| (c.called, c.tool_use_id.as_str(), End::of(c)))
            .collect();
        calls.sort_unstable();
        let latest = calls
            .iter()
            .scan(None, |latest: &mut Option<(End, Seq)>, &(seq, _, end)| {
                let now = match *latest {
                    Some(l) if l.0 >= end => l,
                    _ => (end, seq),
                };
                *latest = Some(now);
                Some(now)
            })
            .collect();

        Self { calls, latest }
    }

    /// The line of a call of this run, other than the check `ran` itself,
    /// that ran beside it: one called before it that ends at its call or
    /// later, or one called within it that ends at its call or later. A
    /// check answered at or before its own call names its own line.
    fn beside(&self, ran: &CallInterval) -> Option<Seq> {
        let start = ran.called;
        let called_before = self.calls.partition_point(|c| c.0 < start);
        let reaches = |end: End| end >= End::At(start);
        if let Some(&(end, seq)) = called_before.checked_sub(1).map(|i| &self.latest[i])
            && reaches(end)
        {
            return Some(seq);
        }
        if ran.answered.is_some_and(|answered| answered <= start) {
            return Some(start);
        }
        let called_within = match End::of(ran) {
            End::At(answered) => self.calls.partition_point(|c| c.0 <= answered),
            End::Never => self.calls.len(),
        };
        self.calls[called_before..called_within]
            .iter()
            .find(|&&(seq, id, end)| (seq != start || id != ran.tool_use_id) && reaches(end))
            .map(|c| c.0)
    }
}

#[cfg(test)]
pub(crate) mod tests;
