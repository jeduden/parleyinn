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
//! naming its run: the subagent's run its `agent_id` names, whose
//! writer's lines carry that agent id, else its harness session's main
//! run (REC-27). Only this node's own runs are read, witnessed or
//! ingested. A run counts as in another worktree only as REC-29 says,
//! by the worktree digests its start observations keep: resolving a
//! session binding's `cwd` on the disk now would make the binding
//! depend on more than the writer logs (I10). `make` ingests every transcript before it reads, and leaves
//! every result `unbound` while one fails to ingest or a hook
//! observation waits outside the record (ENG-42).
//!
//! Within the run that made the call, calls are ordered by their place
//! in its writer's log; a tool call with no tool result runs on, and one
//! run in the background runs on until its completion event. A call of
//! another run leaves the result `unbound` unless REC-29's structural
//! links show it apart (ADR-2612031005); transcript timestamps order no
//! event (REC-12). While the check's run is named by no harness session,
//! nothing orders another run's call, so any leaves it `unbound`
//! (ADR-2611301106). Nothing here reads a clock (I10).

use std::collections::BTreeMap;

use administration::origin::DeviceKeys;
use audit::entry::{Counter, Kind, Occurrence};
use key::signing::PublicKey;
use record::event::{EventKind, Provenance};
use record::id::{Seq, WriterId};
use serde_json::Value;
use store::{Side, Store, StoreError, WorktreeDigest, WorktreeMatch, WorktreeMatchState};

use super::between::{self, Between, RunId};
use super::check_events::{CallInterval, CheckEvents};
use super::links::{self, Agents, Lines, Observed};

/// The hook order and worktree digest a worktree match keeps (REC-28).
pub(crate) type Kept = (Option<u64>, Option<WorktreeDigest>);

/// What the record holds that binds a planned check's result to a tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Recorded {
    /// The worktree matches by the writer of the run they name and the
    /// tool call's tool-use id.
    pub(crate) matches: BTreeMap<(WriterId, String), Vec<WorktreeMatch>>,
    /// Every tool call, any tool's, of each of this node's own runs, by
    /// their writers.
    pub(crate) runs: BTreeMap<WriterId, Vec<CallInterval>>,
    /// What each worktree match keeps of its hook, by its side, keyed as
    /// `matches` is.
    pub(crate) kept: BTreeMap<(WriterId, String), Vec<(Side, Kept)>>,
    /// The run each writer's lines name.
    pub(crate) named: BTreeMap<WriterId, RunId>,
    /// What REC-29 reads of the record.
    pub(crate) links: between::Record,
    /// Why each part of the record that does not read was left out (I6).
    pub(crate) unread: Vec<&'static str>,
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
    /// the record orders against the check (REC-29).
    AnotherRun { run: WriterId },
    /// A call run in the background with no completion event, by its
    /// run's writer: it runs on, whatever else the record shows (REC-29).
    StillRunning { run: WriterId },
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
            Self::StillRunning { .. } => {
                "a tool call run in the background has no completion event"
            }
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
            Self::AnotherRun { run } | Self::StillRunning { run } => Some(format!("run {run}")),
            _ => None,
        }
    }

    /// Why REC-29's `between` leaves the result of a check whose call
    /// `writer` holds `unbound`, naming the run by a writer other than
    /// `writer` where it has one.
    fn between(between: &Between, writer: WriterId) -> Self {
        let run = between
            .writers
            .iter()
            .find(|w| **w != writer)
            .or(between.writers.first())
            .copied()
            .unwrap_or(writer);
        if between.still_running {
            Self::StillRunning { run }
        } else {
            Self::AnotherRun { run }
        }
    }

    /// Of why [`Binding::others`] says other runs block a check whose
    /// call `writer` holds: whether it says more than that writer's own
    /// log does, naming another run, or a run still running a call in the
    /// background.
    fn names_a_run_beside(&self, writer: WriterId) -> bool {
        !matches!(self, Self::AnotherRun { run } if *run == writer)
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
    /// The worktree matches, start and end observations and completion
    /// events `store` holds beside `runs`, the tool calls of each run
    /// this node recorded, and `lines`, what their lines say of each run:
    /// those of the device seat of `node_key` and of each device key it
    /// replaced, and those of each run's own seat. `tests/identity.rs`
    /// takes the replaced keys' seats.
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be read.
    pub(crate) fn read(
        store: &Store,
        node_key: &PublicKey,
        runs: BTreeMap<WriterId, Vec<CallInterval>>,
        lines: Lines,
    ) -> Result<Self, StoreError> {
        let keys = DeviceKeys::load(store, node_key)?;
        let devices = keys
            .device_writer()
            .into_iter()
            .chain(keys.replaced_key_device_writers().iter().copied());
        let mut seen = Seen::default();
        let agents = lines.agents();
        for seat in devices.chain(runs.keys().copied()) {
            seat_events(store, seat, &agents, &mut seen)?;
        }
        let mut observed = seen.observed;
        let mut unread = lines.unread.clone();
        unread.append(&mut seen.unread);
        unread.append(&mut observed.unread);
        let links = links::record(&runs, &lines, observed);

        Ok(Self {
            matches: seen.matches,
            runs,
            kept: seen.kept,
            named: lines.named,
            links,
            unread,
        })
    }

    /// What binds a result to a tree, each run's tool calls indexed once,
    /// so each result is decided in time logarithmic in their number.
    pub(crate) fn binding(&self) -> Binding<'_> {
        Binding {
            recorded: self,
            in_log: self
                .runs
                .iter()
                .map(|(run, calls)| {
                    let completed =
                        |id: &str| self.links.completions.get(&(*run, id.to_owned())).copied();
                    (*run, InLog::new(calls, completed))
                })
                .collect(),
            calling: self
                .runs
                .iter()
                .filter(|(_, calls)| !calls.is_empty())
                .map(|(run, _)| *run)
                .take(2)
                .collect(),
            index: self.links.index(),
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
    /// REC-29's record, indexed once for every check.
    index: between::Index<'a>,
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
        let others = self.others(writer, ran);
        if let Some(call) = in_log.beside(ran) {
            // A run that blocks it too is named, as is its own run while
            // a call it ran in the background still runs (REC-29).
            return Err(match others {
                Err(why) if why.names_a_run_beside(writer) => why,
                _ => Unbound::BesideInItsRun { call },
            });
        }

        others.map(|()| bound)
    }

    /// Whether every run's tool calls but the check's own are shown apart
    /// from the check `ran`, whose call `writer` holds.
    fn others(&self, writer: WriterId, ran: &CallInterval) -> Result<(), Unbound> {
        if let Some(run) = self.recorded.named.get(&writer) {
            return self.apart(run, writer, ran);
        }
        self.calling
            .iter()
            .find(|run| **run != writer)
            .map_or(Ok(()), |run| Err(Unbound::AnotherRun { run: *run }))
    }

    /// Whether REC-29 shows every other run's tool call apart from the
    /// check `ran` of the run `run`, whose call `writer` holds: by the
    /// hook orders its worktree matches keep, and the worktree digest
    /// both keep when they keep the same one.
    fn apart(&self, run: &RunId, writer: WriterId, ran: &CallInterval) -> Result<(), Unbound> {
        let kept = self.recorded.kept.get(&(writer, ran.tool_use_id.clone()));
        let on = |side| {
            let mut on = kept.into_iter().flatten().filter(|(s, _)| *s == side);
            match (on.next(), on.next()) {
                (Some((_, k)), None) => Some(k),
                _ => None,
            }
        };
        let (before, after) = (on(Side::Before), on(Side::After));
        let digest = before
            .and_then(|k| k.1.as_ref())
            .filter(|d| after.and_then(|k| k.1.as_ref()) == Some(*d));
        let check = between::Check {
            run,
            writer,
            call: ran,
            orders: (before.and_then(|k| k.0), after.and_then(|k| k.0)),
            digest,
        };

        self.index
            .between(&check)
            .map_err(|b| Unbound::between(&b, writer))
    }
}

/// What the structural events of the seats read hold that binds a
/// result: each worktree match with what it keeps, by the writer of the
/// run it names and its tool-use id, and the start and end observations
/// and completion events.
#[derive(Debug, Default)]
struct Seen {
    matches: BTreeMap<(WriterId, String), Vec<WorktreeMatch>>,
    kept: BTreeMap<(WriterId, String), Vec<(Side, Kept)>>,
    observed: Observed,
    /// Why each worktree match that does not read was left out.
    unread: Vec<&'static str>,
}

impl Seen {
    /// Adds what the structural event of `kind` with `content` holds. A
    /// worktree match that names an agent id is keyed to the one writer
    /// whose lines name that subagent's run in its harness session (see
    /// `lines`), and is left out when no one writer's do, so it never
    /// binds another run's check.
    fn add(&mut self, kind: EventKind, content: &Value, agents: &Agents<'_>) {
        self.observed.add(kind, content);
        if kind != EventKind::HookObservation {
            return;
        }
        let session = content.get("harness_session").and_then(Value::as_str);
        let found = worktree_matches(content);
        if found.is_empty()
            && (content.get("tool_use_id").is_some() || content.get("side").is_some())
        {
            self.unread
                .push("a worktree match names no run or tool call");
        }
        let fields = if found.is_empty() {
            (None, None)
        } else {
            kept(content, &mut self.unread)
        };
        for ((run, id), found) in found {
            let writer = match (&found.agent_id, session) {
                (None, _) => Some(run),
                (Some(agent), Some(session)) => agents.writer_of(session, agent),
                (Some(_), None) => None,
            };
            let Some(writer) = writer else {
                self.unread
                    .push("a worktree match's agent id names no one run");
                continue;
            };
            let key = (writer, id);
            self.kept
                .entry(key.clone())
                .or_default()
                .push((found.side, fields.clone()));
            self.matches.entry(key).or_default().push(found);
        }
    }
}

/// Adds to `seen` what the hook observations and completion events of
/// the seat whose writer is `seat` record: `parinn ingest` appends them
/// to the device seat, and live ingest its hook observations to the main
/// run's run seat (REC-19).
fn seat_events(
    store: &Store,
    seat: WriterId,
    agents: &Agents<'_>,
    seen: &mut Seen,
) -> Result<(), StoreError> {
    store.visit_log(
        seat,
        &|kind, provenance| {
            matches!(
                kind,
                EventKind::HookObservation | EventKind::CompletionEvent
            ) && *provenance == Provenance::Structural
        },
        &mut |event| {
            if let Some(content) = event.content.as_ref() {
                seen.add(event.link.header.kind, content, agents);
            }
        },
    )
}

/// The hook order and worktree digest a hook observation's `content`
/// keeps: none of either that it does not keep, and none of either that
/// does not read, counted in `unread` (I6).
fn kept(content: &Value, unread: &mut Vec<&'static str>) -> Kept {
    let field = |key| content.get(key).filter(|v| !v.is_null());
    let order = field("hook_order").map(Value::as_u64);
    if order == Some(None) {
        unread.push("a worktree match's hook order does not read");
    }
    let digest = match (field("worktree_digest"), field("digest_key")) {
        (None, None) => None,
        (digest, key) => {
            let read = digest
                .and_then(Value::as_str)
                .zip(key.and_then(Value::as_str))
                .map(|(digest, key)| WorktreeDigest {
                    digest: digest.to_owned(),
                    key: key.to_owned(),
                });
            if read.is_none() {
                unread.push("a worktree match's worktree digest does not read");
            }
            read
        }
    };

    (order.flatten(), digest)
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
                agent_id: text("agent_id").map(str::to_owned),
            };
            ((run, id.to_owned()), found)
        })
        .collect()
}

/// The end of a tool call: the seq of the line that answered it, or of
/// its completion event's background-end line for one run in the
/// background; never while it runs on: not answered, or answered at or
/// before its own line, as no answer can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum End {
    At(Seq),
    Never,
}

impl End {
    fn of(call: &CallInterval, completed: Option<Seq>) -> Self {
        let at = if call.background {
            completed
        } else {
            call.answered
        };
        match at {
            Some(at) if at > call.called => Self::At(at),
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
    /// `calls`, each run in the background ending where `completed`
    /// says, by its tool-use id.
    fn new(calls: &'a [CallInterval], completed: impl Fn(&str) -> Option<Seq>) -> Self {
        let mut calls: Vec<_> = calls
            .iter()
            .map(|c| {
                let end = End::of(c, completed(&c.tool_use_id));
                (c.called, c.tool_use_id.as_str(), end)
            })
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
        let called_within = match End::of(ran, None) {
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
