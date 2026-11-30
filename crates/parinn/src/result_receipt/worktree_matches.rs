//! The tree a planned check's result is bound to (REC-27, LANE-05): its
//! commit's tree only when exactly one worktree match before its call
//! and exactly one after it, matched by tool-use id to the run that
//! recorded the call, both say `matches` for that commit and tree; no
//! other tool call of any run in that worktree ran beside it, a sibling
//! subagent's included; and no call run in the background may still be
//! running. Otherwise its result is `unbound`.
//!
//! The worktree matches are the hook observations this node's own
//! device seat recorded (PRV-02, PRV-08), each naming its run. Only this
//! node's own ingested runs are read, as for the captures, and every one
//! of them counts as in that worktree: the record holds no run's
//! resolved worktree, and resolving a session binding's `cwd` on the
//! disk now would make the binding depend on more than the writer logs
//! (I10). What cannot be decided is never read as bound: a tool call
//! with no tool result, or run in the background, runs on; a line with
//! no transcript timestamp may sit anywhere in time.
//!
//! Within the run that made the call, calls are ordered by their place
//! in its writer's log; across runs, only their transcript timestamps
//! can show two calls apart (REC-27); they order no event (REC-12).
//! Nothing here reads a clock (I10).

use std::collections::BTreeMap;

use administration::origin::KeySet;
use key::signing::PublicKey;
use record::event::{EventKind, Provenance};
use record::id::{Seq, WriterId};
use serde_json::Value;
use store::{Side, Store, StoreError, WorktreeMatch, WorktreeMatchState};

use super::check_events::{CallInterval, CheckEvents, TranscriptTimestamp};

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

impl Recorded {
    /// The worktree matches `store` holds beside `runs`, the tool calls
    /// of each of this node's own runs: those of the device seat of
    /// `node_key`, while it is this node's own (none otherwise).
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be read.
    pub(crate) fn read(
        store: &Store,
        node_key: &PublicKey,
        runs: BTreeMap<WriterId, Vec<CallInterval>>,
    ) -> Result<Self, StoreError> {
        let matches = match KeySet::load(store, node_key)?.device_writer() {
            Some(device) => device_worktree_matches(store, device)?,
            None => BTreeMap::new(),
        };

        Ok(Self { matches, runs })
    }

    /// What binds a result to a tree, its runs' tool calls indexed once,
    /// so each result is decided in time logarithmic in their number
    /// (NFR-05).
    pub(crate) fn binding(&self) -> Binding<'_> {
        Binding {
            recorded: self,
            in_log: self
                .runs
                .iter()
                .map(|(run, calls)| (*run, InLog::new(calls)))
                .collect(),
            in_time: InTime::new(&self.runs),
        }
    }
}

/// A [`Recorded`] with its runs' tool calls indexed by their places in
/// each run's log and by their transcript timestamps.
#[derive(Debug)]
pub(crate) struct Binding<'a> {
    recorded: &'a Recorded,
    in_log: BTreeMap<WriterId, InLog<'a>>,
    in_time: InTime,
}

impl Binding<'_> {
    /// The tree `events`' result is bound to: `tree`, when the record
    /// binds it to `commit`'s tree `tree` as REC-27 says; none, its
    /// result `unbound`, otherwise.
    pub(crate) fn tree(&self, events: &CheckEvents, commit: &str, tree: &str) -> Option<String> {
        let writer = events.call.writer;
        let ran = &events.ran;
        let found = self
            .recorded
            .matches
            .get(&(writer, ran.tool_use_id.clone()))?;
        let holds = |side| {
            let mut on = found.iter().filter(|m| m.side == side);
            match (on.next(), on.next()) {
                (Some(m), None) => {
                    m.state == WorktreeMatchState::Matches
                        && m.commit_id.as_deref() == Some(commit)
                        && m.tree_id.as_deref() == Some(tree)
                }
                _ => false,
            }
        };
        if ran.background || !holds(Side::Before) || !holds(Side::After) {
            return None;
        }
        let alone = !self.in_log.get(&writer)?.beside(ran) && !self.in_time.beside(writer, ran);

        alone.then(|| tree.to_owned())
    }
}

/// The worktree matches the hook observations of the device seat whose
/// writer is `device` record, by their run's writer and tool-use id.
fn device_worktree_matches(
    store: &Store,
    device: WriterId,
) -> Result<BTreeMap<(WriterId, String), Vec<WorktreeMatch>>, StoreError> {
    let mut matches: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let visited = store.visit_log(
        device,
        &|kind, provenance| {
            kind == EventKind::HookObservation && *provenance == Provenance::Structural
        },
        &mut |event| {
            let content = event.content.as_ref();
            for (key, found) in content.map(worktree_matches).unwrap_or_default() {
                matches.entry(key).or_default().push(found);
            }
        },
    );

    visited.map(|()| matches)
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
            };
            ((run, id.to_owned()), found)
        })
        .collect()
}

/// The end of a tool call: a place, or never while it runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum End<T> {
    At(T),
    Never,
}

/// The end of `call` by `of`: never while it runs on, run in the
/// background or not answered at a known place.
fn end<T>(call: &CallInterval, of: impl Fn(&CallInterval) -> Option<T>) -> End<T> {
    match of(call) {
        Some(at) if !call.background => End::At(at),
        _ => End::Never,
    }
}

/// The seq of the line that answered `call`.
fn answered_seq(call: &CallInterval) -> Option<Seq> {
    call.answered.map(|m| m.seq)
}

/// The transcript timestamp of the line that answered `call`.
fn answered_at(call: &CallInterval) -> Option<TranscriptTimestamp> {
    call.answered.and_then(|m| m.transcript_timestamp)
}

/// One run's tool calls by their places in its log: each one's line,
/// tool-use id and end, in the order of their lines, with the latest end
/// of the calls up to each.
#[derive(Debug)]
struct InLog<'a> {
    calls: Vec<(Seq, &'a str, End<Seq>)>,
    latest: Vec<End<Seq>>,
}

impl<'a> InLog<'a> {
    fn new(calls: &'a [CallInterval]) -> Self {
        let mut calls: Vec<_> = calls
            .iter()
            .map(|c| (c.called.seq, c.tool_use_id.as_str(), end(c, answered_seq)))
            .collect();
        calls.sort_unstable();
        let latest = calls
            .iter()
            .scan(None, |latest: &mut Option<End<Seq>>, &(_, _, end)| {
                let now = latest.map_or(end, |l| l.max(end));
                *latest = Some(now);
                Some(now)
            })
            .collect();

        Self { calls, latest }
    }

    /// Whether a call of this run other than the check `ran` itself ran
    /// beside it: one called before it that ends at its call or later, or
    /// one called within it that ends at its call or later. A check
    /// answered before its own call is beside every call.
    fn beside(&self, ran: &CallInterval) -> bool {
        let start = ran.called.seq;
        let called_before = self.calls.partition_point(|c| c.0 < start);
        let reaches = |end: End<Seq>| end >= End::At(start);
        if called_before > 0 && reaches(self.latest[called_before - 1]) {
            return true;
        }
        let called_within = match end(ran, answered_seq) {
            End::At(answered) if answered < start => return true,
            End::At(answered) => self.calls.partition_point(|c| c.0 <= answered),
            End::Never => self.calls.len(),
        };
        self.calls[called_before..called_within]
            .iter()
            .any(|&(seq, id, end)| (seq != start || id != ran.tool_use_id) && reaches(end))
    }
}

/// The latest end of the tool calls up to one, the run of a call that
/// ends then, and the latest end of any other run's call.
#[derive(Debug, Clone, Copy)]
struct Latest {
    end: End<TranscriptTimestamp>,
    run: WriterId,
    other: Option<End<TranscriptTimestamp>>,
}

/// Every run's tool calls by their transcript timestamps: each one's
/// start, none before every time, its end and its run, in order of
/// start, with the [`Latest`] of the calls up to each.
#[derive(Debug)]
struct InTime {
    calls: Vec<(
        Option<TranscriptTimestamp>,
        End<TranscriptTimestamp>,
        WriterId,
    )>,
    latest: Vec<Latest>,
}

impl InTime {
    fn new(runs: &BTreeMap<WriterId, Vec<CallInterval>>) -> Self {
        let mut calls: Vec<_> = runs
            .iter()
            .flat_map(|(run, calls)| {
                calls
                    .iter()
                    .map(|c| (c.called.transcript_timestamp, end(c, answered_at), *run))
            })
            .collect();
        calls.sort_unstable();
        let latest = calls
            .iter()
            .scan(None, |latest: &mut Option<Latest>, &(_, end, run)| {
                let now = match *latest {
                    None => Latest {
                        end,
                        run,
                        other: None,
                    },
                    Some(l) if l.run == run => Latest {
                        end: l.end.max(end),
                        ..l
                    },
                    Some(l) if end > l.end => Latest {
                        end,
                        run,
                        other: Some(l.end),
                    },
                    Some(l) => Latest {
                        other: Some(l.other.map_or(end, |o| o.max(end))),
                        ..l
                    },
                };
                *latest = Some(now);
                Some(now)
            })
            .collect();

        Self { calls, latest }
    }

    /// Whether a call of a run other than `own` ran beside the check
    /// `ran`: unless their transcript timestamps show it answered before
    /// the check's call or called after the check's result (REC-27). They
    /// order no event (REC-12); a call not answered, or not stamped, may
    /// lie anywhere from its call on.
    fn beside(&self, own: WriterId, ran: &CallInterval) -> bool {
        let called_by_its_end = match end(ran, answered_at) {
            End::At(answered) => self
                .calls
                .partition_point(|c| c.0.is_none_or(|at| at <= answered)),
            End::Never => self.calls.len(),
        };
        let Some(latest) = called_by_its_end.checked_sub(1).map(|i| self.latest[i]) else {
            return false;
        };
        let other = if latest.run == own {
            latest.other
        } else {
            Some(latest.end)
        };
        let start = ran.called.transcript_timestamp;

        other.is_some_and(|end| start.is_none_or(|at| end >= End::At(at)))
    }
}

#[cfg(test)]
pub(crate) mod tests;
