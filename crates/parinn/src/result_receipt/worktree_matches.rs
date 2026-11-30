//! The tree a planned check's result is bound to (REC-27, LANE-05): its
//! commit's tree only when exactly one worktree match before its call
//! and exactly one after it, matched by tool-use id to the run that
//! recorded the call, both say `matches` for that commit and tree; no
//! other tool call of any run in that worktree ran beside it, a sibling
//! subagent's included; and no call run in the background may still be
//! running. Otherwise its result is `unbound`.
//!
//! The worktree matches are the hook observations this node's own
//! device seat recorded (PRV-02, PRV-08), each naming its run; a run's
//! worktree is the one the `cwd` of its harness session's session
//! binding lies in, resolved through symbolic links and located as the
//! hook handler locates it (SEC-18). Only this node's own ingested runs
//! are read, as for the captures. What cannot be decided is never read
//! as bound: a run whose worktree is not found may share any worktree; a
//! tool call with no tool result, or run in the background, runs on; a
//! line with no transcript timestamp may sit anywhere in time.
//!
//! Within the run that made the call, calls are ordered by their place
//! in its writer's log; across runs, by their transcript timestamps,
//! recorded in the record (REC-12). Nothing here reads a clock (I10).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use administration::origin::KeySet;
use key::signing::PublicKey;
use record::event::{EventKind, Provenance};
use record::id::WriterId;
use serde_json::Value;
use store::{Side, Store, StoreError, WorktreeMatch, WorktreeMatchState};

use super::check_events::{CallInterval, CheckEvents};

/// One of this node's own runs, as binding reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Run {
    /// The root of the worktree its harness session's session binding's
    /// `cwd` lies in: none when it is not found.
    pub(crate) worktree: Option<PathBuf>,
    /// Every tool call it recorded, any tool's.
    pub(crate) calls: Vec<CallInterval>,
}

/// What the record holds that binds a planned check's result to a tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Recorded {
    /// The worktree matches by the writer of the run they name and the
    /// tool call's tool-use id.
    pub(crate) matches: BTreeMap<(WriterId, String), Vec<WorktreeMatch>>,
    /// This node's own runs by their writers.
    pub(crate) runs: BTreeMap<WriterId, Run>,
}

impl Recorded {
    /// What `store` holds for the runs `calls` names, each with the tool
    /// calls it recorded: the worktree matches of the device seat of
    /// `node_key`, while it is this node's own (none otherwise), and the
    /// worktree of each run, `worktree` giving the root of the worktree a
    /// session binding's `cwd` lies in.
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be read.
    pub(crate) fn read(
        store: &Store,
        node_key: &PublicKey,
        calls: BTreeMap<WriterId, Vec<CallInterval>>,
        worktree: &dyn Fn(&str) -> Option<PathBuf>,
    ) -> Result<Self, StoreError> {
        let matches = match KeySet::load(store, node_key)?.device_writer() {
            Some(device) => device_matches(store, device)?,
            None => BTreeMap::new(),
        };
        let mut sessions = BTreeMap::new();
        let mut runs = BTreeMap::new();
        for (writer, calls) in calls {
            let found = match store.ingested_run_of(writer)? {
                Some(run) => session_worktree(store, &mut sessions, run.harness_session, worktree)?,
                None => None,
            };
            runs.insert(
                writer,
                Run {
                    worktree: found,
                    calls,
                },
            );
        }

        Ok(Self { matches, runs })
    }

    /// The tree `events`' result is bound to: `tree`, when the record
    /// binds it to `commit`'s tree `tree` as REC-27 says; none, its
    /// result `unbound`, otherwise.
    pub(crate) fn tree(&self, events: &CheckEvents, commit: &str, tree: &str) -> Option<String> {
        let writer = events.call.writer;
        let ran = &events.ran;
        let found = self.matches.get(&(writer, ran.tool_use_id.clone()))?;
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
        let own = self.runs.get(&writer)?;
        let alone = self.runs.iter().all(|(other, run)| {
            if *other == writer {
                run.calls
                    .iter()
                    .filter(|c| c.called.seq != ran.called.seq || c.tool_use_id != ran.tool_use_id)
                    .all(|c| !beside_in_log(c, ran))
            } else {
                !may_share(own.worktree.as_deref(), run.worktree.as_deref())
                    || run
                        .calls
                        .iter()
                        .filter(|c| c.tool_use_id != ran.tool_use_id)
                        .all(|c| !beside_in_time(c, ran))
            }
        });

        alone.then(|| tree.to_owned())
    }
}

/// The worktree matches the hook observations of the device seat whose
/// writer is `device` record, by their run's writer and tool-use id.
fn device_matches(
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

/// The worktree of `session`, found once: the one `worktree` gives for
/// the `cwd` of its session binding, the `SessionStart` hook
/// observation an MCP server took.
fn session_worktree(
    store: &Store,
    sessions: &mut BTreeMap<String, Option<PathBuf>>,
    session: String,
    worktree: &dyn Fn(&str) -> Option<PathBuf>,
) -> Result<Option<PathBuf>, StoreError> {
    if let Some(known) = sessions.get(&session) {
        return Ok(known.clone());
    }
    let found = store
        .taken_session_start(&session)?
        .and_then(|held| worktree(&held.observation.cwd));
    sessions.insert(session, found.clone());

    Ok(found)
}

/// The root of the worktree `cwd` lies in, as the hook handler finds it
/// (SEC-18): resolved through symbolic links, then the nearest directory
/// holding `.git`, below `ceiling`. None when it cannot be resolved or
/// lies in no repository.
pub(crate) fn worktree_root(cwd: &str, ceiling: Option<&Path>) -> Option<PathBuf> {
    let resolved = fs::canonicalize(cwd).ok()?;

    repository::locate(&resolved, ceiling)
        .ok()
        .flatten()
        .map(|located| located.worktree)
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

/// Whether two runs, their worktrees' roots `a` and `b`, may share a
/// worktree: unless both were found and differ.
fn may_share(a: Option<&Path>, b: Option<&Path>) -> bool {
    a.zip(b).is_none_or(|(a, b)| a == b)
}

/// Whether `a <= b`, an unknown start lying before every place and an
/// unknown end after it.
fn before<T: Ord>(a: Option<T>, b: Option<T>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a <= b,
        _ => true,
    }
}

/// Whether two spells, each from its start to its end, meet.
fn meet<T: Ord + Copy>(one: (Option<T>, Option<T>), other: (Option<T>, Option<T>)) -> bool {
    before(one.0, other.1) && before(other.0, one.1)
}

/// The end of `call`: none, after every place, while it runs on.
fn end<T>(call: &CallInterval, of: impl Fn(&CallInterval) -> Option<T>) -> Option<T> {
    if call.background { None } else { of(call) }
}

/// Whether `call`, of the same run as the check `ran`, ran beside it, by
/// their places in that run's log.
fn beside_in_log(call: &CallInterval, ran: &CallInterval) -> bool {
    let seq = |c: &CallInterval| c.answered.map(|m| m.seq);
    meet(
        (Some(call.called.seq), end(call, seq)),
        (Some(ran.called.seq), seq(ran)),
    )
}

/// Whether `call`, of another run, ran beside the check `ran`, by their
/// transcript timestamps.
fn beside_in_time(call: &CallInterval, ran: &CallInterval) -> bool {
    let at = |c: &CallInterval| c.answered.and_then(|m| m.at);
    meet((call.called.at, end(call, at)), (ran.called.at, at(ran)))
}

#[cfg(test)]
pub(crate) mod tests;
