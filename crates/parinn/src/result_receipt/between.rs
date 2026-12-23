//! Whether another run's tool call ran between a planned check's two
//! worktree matches (REC-29): it counts as running between them unless
//! the record's structure shows (a) its harness session is in another
//! worktree, (b) its harness session did not run between the matches,
//! or (c) its run and the check's run descend, through parent links,
//! from one run in whose writer their calls are ordered. Transcript
//! timestamps never count (REC-12).
//!
//! It fails closed. A call run in the background with no completion
//! event runs on, in any run. A run's calls are ordered by `seq` only
//! within one writer, so a call of a run in a writer other than the one
//! that holds the check's call, or the parent's call, runs between. A
//! parent link that names no tool call, and an observation or match
//! with no hook order, orders nothing. A run with no start observation
//! counts as in the check's worktree and running. It reads only what it
//! is given, from the writer logs and the node's key set: no clock, no
//! disk (I10).

use std::collections::{BTreeMap, BTreeSet};

use record::id::{Seq, WriterId};
use store::WorktreeDigest;

use super::check_events::CallInterval;

/// A run, as the harness names it: its harness session and the agent id
/// of a subagent's run, none for the harness session's main run.
pub(crate) type RunId = (String, Option<String>);

/// One step up a run's lineage: the run, with the link to its parent's
/// tool call, by the writer whose log holds it and its tool-use id; none
/// for the main run at its top.
type Step = (RunId, Option<(WriterId, String)>);

/// What the record holds of one run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Run {
    /// Its tool calls, by the writer whose log holds each.
    pub(crate) calls: BTreeMap<WriterId, Vec<CallInterval>>,
    /// Its parent link: the `Agent` tool call of its parent's run that
    /// started it, none for a main run.
    pub(crate) parent: Parent,
    /// A tool result names its agent id by `resumedAgentId` or
    /// `revivedAgentId`: the harness continued it, in the background, so
    /// it counts as holding a call run in the background (REC-02).
    pub(crate) continued: bool,
}

/// A run's parent link (REC-02).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Parent {
    /// A harness session's main run has none.
    #[default]
    None,
    /// The `Agent` tool call, by its tool-use id, in the log of `writer`.
    Names { writer: WriterId, call: String },
    /// One that names no tool call: no tool result names its agent id,
    /// or two tool results or two runs claim it, a tool result that
    /// continues it among them. It orders nothing.
    NamesNothing,
}

/// A harness session's start and end observations (REC-28).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Session {
    /// Each start observation's hook order and worktree digest.
    pub(crate) starts: Vec<(Option<u64>, Option<WorktreeDigest>)>,
    /// Each end observation's hook order.
    pub(crate) ends: Vec<Option<u64>>,
}

/// What REC-29 reads of the record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) runs: BTreeMap<RunId, Run>,
    pub(crate) sessions: BTreeMap<String, Session>,
    /// Each completion event (REC-28): the call it ends, by the writer
    /// whose log holds its background-end line and its tool-use id, with
    /// that line's seq.
    pub(crate) completions: BTreeMap<(WriterId, String), Seq>,
}

/// A planned check whose two worktree matches both say `matches`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Check<'a> {
    pub(crate) run: &'a RunId,
    /// The writer whose log holds its tool call.
    pub(crate) writer: WriterId,
    pub(crate) call: &'a CallInterval,
    /// The hook orders of its worktree matches, before and after.
    pub(crate) orders: (Option<u64>, Option<u64>),
    /// The worktree digest both its matches keep; none when they keep
    /// none, or two.
    pub(crate) digest: Option<&'a WorktreeDigest>,
}

/// A run whose tool call counts as running between the check's matches,
/// named by its run and its writers, never by transcript text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Between {
    pub(crate) run: RunId,
    pub(crate) writers: Vec<WriterId>,
    /// It holds a call run in the background with no completion event,
    /// which runs on whatever else the record shows.
    pub(crate) still_running: bool,
}

impl Record {
    /// Whether every tool call of a run other than `check`'s is shown
    /// not to run between its matches; else the first run, in run order,
    /// whose call counts as running between them.
    #[cfg(test)]
    pub(crate) fn between(&self, check: &Check<'_>) -> Result<(), Between> {
        self.index().between(check)
    }

    /// The record with each writer's run and each writer's child runs
    /// indexed once, so each check is decided in time near linear in
    /// the runs (NFR-05).
    pub(crate) fn index(&self) -> Index<'_> {
        let mut run_of = BTreeMap::new();
        for (id, run) in &self.runs {
            for writer in run.calls.keys() {
                run_of.entry(*writer).or_insert(id);
            }
        }
        let mut children: BTreeMap<WriterId, Vec<&RunId>> = BTreeMap::new();
        for (id, run) in &self.runs {
            if let Parent::Names { writer, .. } = &run.parent {
                children.entry(*writer).or_default().push(id);
            }
        }

        let mut index = Index {
            record: self,
            run_of,
            children,
            unended: None,
        };
        index.unended = index.first_unended();
        index
    }
}

/// A [`Record`] with the run whose calls each writer holds, and the runs
/// whose parent link names a call each writer holds, looked up by
/// writer. Its maps are ordered (I10).
#[derive(Debug)]
pub(crate) struct Index<'r> {
    record: &'r Record,
    run_of: BTreeMap<WriterId, &'r RunId>,
    children: BTreeMap<WriterId, Vec<&'r RunId>>,
    /// The first run, in run order, holding a call run in the background
    /// with no completion event in its own writer's log after it: found
    /// once, as it does not depend on the check (NFR-05).
    unended: Option<&'r RunId>,
}

impl<'r> Index<'r> {
    /// As [`Record::between`] says.
    pub(crate) fn between(&self, check: &Check<'_>) -> Result<(), Between> {
        let blocked = |id: &RunId| Between {
            run: id.clone(),
            writers: self.record.runs.get(id).map(writers).unwrap_or_default(),
            still_running: false,
        };
        if let Some(id) = self.unended {
            return Err(Between {
                still_running: true,
                ..blocked(id)
            });
        }
        if let Some(id) = self.continued_above(check.run) {
            // The check's own run is not another run: where one that
            // runs beside it blocks it too, that run is named.
            let other = (id == *check.run)
                .then(|| self.first_beside(check))
                .flatten();
            return Err(blocked(other.unwrap_or(&id)));
        }
        let own = self.record.runs.get(check.run);
        if own.is_some_and(|run| run.calls.keys().any(|w| *w != check.writer)) {
            return Err(blocked(check.run));
        }
        self.record
            .runs
            .iter()
            .filter(|(id, run)| *id != check.run && run.calls.values().any(|c| !c.is_empty()))
            .find(|(id, _)| !self.apart(id, check))
            .map_or(Ok(()), |(id, _)| Err(blocked(id)))
    }

    /// The first run other than the check's, in run order, holding a call
    /// that neither (a) nor (b) shows apart from `check`: what a
    /// continued check run is blocked by, as (c) shows it apart from
    /// none.
    fn first_beside(&self, check: &Check<'_>) -> Option<&'r RunId> {
        let record = self.record;
        record
            .runs
            .iter()
            .filter(|(id, run)| *id != check.run && run.calls.values().any(|c| !c.is_empty()))
            .map(|(id, _)| id)
            .find(|id| !self.elsewhere(&id.0, check) && !self.not_running(&id.0, check))
    }

    /// The first run, from `id` up its parent links naming a tool call,
    /// that a tool result continued: no result in it, or in a run reached
    /// through it, binds as clean, even when no other run holds a call
    /// (REC-02, REC-29).
    fn continued_above(&self, id: &RunId) -> Option<RunId> {
        let mut seen = BTreeSet::new();
        let mut at = id;
        while seen.insert(at) {
            let run = self.record.runs.get(at)?;
            if run.continued {
                return Some(at.clone());
            }
            let Parent::Names { writer, .. } = &run.parent else {
                return None;
            };
            at = self.run_of(*writer)?;
        }
        None
    }

    /// As [`Index::unended`] says.
    fn first_unended(&self) -> Option<&'r RunId> {
        self.record.runs.iter().find_map(|(id, run)| {
            run.calls
                .iter()
                .any(|(w, calls)| {
                    calls
                        .iter()
                        .any(|c| c.background && self.end(*w, c).is_none())
                })
                .then_some(id)
        })
    }

    /// Whether the record's structure shows that no call of the run `id`
    /// ran between `check`'s matches: by (a), (b) or (c).
    fn apart(&self, id: &RunId, check: &Check<'_>) -> bool {
        self.elsewhere(&id.0, check) || self.not_running(&id.0, check) || self.ordered(id, check)
    }

    /// (a): every start observation of `session`, one at least, keeps a
    /// worktree digest under the device key of the check's matches that
    /// differs from theirs.
    fn elsewhere(&self, session: &str, check: &Check<'_>) -> bool {
        let (Some(digest), Some(observed)) = (check.digest, self.record.sessions.get(session))
        else {
            return false;
        };
        !observed.starts.is_empty()
            && observed.starts.iter().all(|(_, d)| {
                d.as_ref()
                    .is_some_and(|d| d.key == digest.key && d.digest != digest.digest)
            })
    }

    /// (b): `session` did not run between the check's matches: its latest
    /// start or end observation before the first, in hook order, is an
    /// end observation, or it has none before the first and a start
    /// observation after the second; and none of its start observations
    /// lies between the two. Any observation of it with no hook order,
    /// or no start observation of it, leaves this unshown.
    fn not_running(&self, session: &str, check: &Check<'_>) -> bool {
        let ((Some(first), Some(second)), Some(observed)) =
            (check.orders, self.record.sessions.get(session))
        else {
            return false;
        };
        let starts: Option<Vec<u64>> = observed.starts.iter().map(|(o, _)| *o).collect();
        let ends: Option<Vec<u64>> = observed.ends.iter().copied().collect();
        let (Some(starts), Some(ends)) = (starts, ends) else {
            return false;
        };
        if starts.is_empty() || starts.iter().any(|o| first < *o && *o < second) {
            return false;
        }
        let latest_start = starts.iter().filter(|o| **o < first).max();
        let latest_end = ends.iter().filter(|o| **o < first).max();
        match (latest_start, latest_end) {
            (_, Some(end)) if latest_start.is_none_or(|start| start < end) => true,
            (None, None) => starts.iter().any(|o| *o > second),
            _ => false,
        }
    }

    /// (c): the run `id` and the check's run descend, through parent
    /// links naming their parent's tool call, from one run, in whose
    /// writer each of `id`'s calls, or the call it descends from, and the
    /// check's call, or the call the check's run descends from, are
    /// ordered. A run reached through a parent link counts only when it
    /// and every run below it hold no call run in the background, on
    /// either side.
    fn ordered(&self, id: &RunId, check: &Check<'_>) -> bool {
        let (Some(theirs), Some(ours)) = (self.lineage(id), self.lineage(check.run)) else {
            return false;
        };
        let Some((common, ours_below)) = ours
            .iter()
            .enumerate()
            .find(|(_, step)| theirs.iter().any(|t| t.0 == step.0))
            .map(|(i, step)| (step.0.clone(), i))
        else {
            return false;
        };
        let theirs_below = theirs.iter().position(|t| t.0 == common).unwrap_or(0);
        let Some(ours_call) = self.side(&ours, ours_below, check) else {
            return false;
        };
        if ours_below > 0 && self.background_below(&ours[ours_below - 1].0) {
            return false;
        }
        if theirs_below == 0 {
            return self.own_calls_ordered(id, ours_call);
        }
        let (child, _) = &theirs[theirs_below - 1];
        if self.background_below(child) {
            return false;
        }
        let (_, link) = &theirs[theirs_below - 1];
        link.as_ref()
            .and_then(|(writer, call)| Some((*writer, self.call(*writer, call)?)))
            .is_some_and(|theirs_call| self.apart_in_writer(theirs_call, ours_call))
    }

    /// The runs from `id` up its parent links, each with the link that
    /// leads to its parent: none when a link names no tool call, names a
    /// run the record does not hold, or loops.
    fn lineage(&self, id: &RunId) -> Option<Vec<Step>> {
        let mut steps = Vec::new();
        let mut seen = BTreeSet::new();
        let mut at = id.clone();
        loop {
            if !seen.insert(at.clone()) {
                return None;
            }
            let run = self.record.runs.get(&at)?;
            match &run.parent {
                Parent::None => {
                    steps.push((at, None));
                    return Some(steps);
                }
                Parent::NamesNothing => return None,
                Parent::Names { writer, call } => {
                    let parent = self.run_of(*writer)?.clone();
                    steps.push((at, Some((*writer, call.clone()))));
                    at = parent;
                }
            }
        }
    }

    /// The check's side in the common run: its own call when the check's
    /// run is that run, else the call its lineage descends through, with
    /// the writer that holds it.
    fn side<'s>(
        &'s self,
        ours: &[Step],
        below: usize,
        check: &'s Check<'_>,
    ) -> Option<(WriterId, &'s CallInterval)> {
        if below == 0 {
            return Some((check.writer, check.call));
        }
        let (writer, call) = ours[below - 1].1.as_ref()?;
        Some((*writer, self.call(*writer, call)?))
    }

    /// Whether each call of the run `id`, the common run itself, other
    /// than the call `ours` the check's run descends from, is ordered
    /// against it in its writer.
    fn own_calls_ordered(&self, id: &RunId, ours: (WriterId, &CallInterval)) -> bool {
        self.record.runs.get(id).is_some_and(|run| {
            run.calls.iter().all(|(writer, calls)| {
                calls
                    .iter()
                    .filter(|c| !(*writer == ours.0 && c.tool_use_id == ours.1.tool_use_id))
                    .all(|c| self.apart_in_writer((*writer, c), ours))
            })
        })
    }

    /// Whether `a` and `b` lie in one writer and one is answered before
    /// the other is made.
    fn apart_in_writer(&self, a: (WriterId, &CallInterval), b: (WriterId, &CallInterval)) -> bool {
        let before = |x: (WriterId, &CallInterval), y: (WriterId, &CallInterval)| {
            self.end(x.0, x.1).is_some_and(|end| end < y.1.called)
        };
        a.0 == b.0 && (before(a, b) || before(b, a))
    }

    /// Where `call`, in the log of `writer`, ends: a foreground call at
    /// the tool result that answered it after it, a call run in the
    /// background at its completion event's line after it; none while it
    /// runs on.
    fn end(&self, writer: WriterId, call: &CallInterval) -> Option<Seq> {
        let at = if call.background {
            self.record
                .completions
                .get(&(writer, call.tool_use_id.clone()))
                .copied()
        } else {
            call.answered
        };
        at.filter(|at| *at > call.called)
    }

    /// Whether the run `id`, or any run below it through parent links,
    /// holds a call run in the background, a continued subagent's run
    /// counting as one that does (REC-02).
    fn background_below(&self, id: &RunId) -> bool {
        let mut below = vec![id];
        let mut seen = BTreeSet::new();
        while let Some(at) = below.pop() {
            if seen.insert(at)
                && let Some(run) = self.record.runs.get(at)
            {
                if run.continued || run.calls.values().flatten().any(|c| c.background) {
                    return true;
                }
                for writer in run.calls.keys() {
                    below.extend(self.children.get(writer).into_iter().flatten().copied());
                }
            }
        }
        false
    }

    /// The run whose log `writer` is.
    fn run_of(&self, writer: WriterId) -> Option<&RunId> {
        self.run_of.get(&writer).copied()
    }

    /// The tool call `id` in the log of `writer`, when exactly one.
    fn call(&self, writer: WriterId, id: &str) -> Option<&CallInterval> {
        let run = self.record.runs.get(self.run_of(writer)?)?;
        let mut found = run
            .calls
            .get(&writer)?
            .iter()
            .filter(|c| c.tool_use_id == id);
        match (found.next(), found.next()) {
            (Some(call), None) => Some(call),
            _ => None,
        }
    }
}

/// The writers of `run`, in writer-id order.
fn writers(run: &Run) -> Vec<WriterId> {
    run.calls.keys().copied().collect()
}

#[cfg(test)]
mod tests;
