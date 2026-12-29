//! The rooms of the run a restore block is for (PIN-10), as the record
//! has them.
//!
//! A hook names its harness session alone. After a compaction the block
//! may so be for any of that harness session's runs, its candidate runs:
//! no hook input or transcript names the run that compacts (ASM-06). No
//! run carries a sandbox state yet, so no transcript line ends that
//! ambiguity either once the harness started a subagent (INJ-05).
//!
//! A subagent's run may compact before ingest has recorded any of it, as
//! where the MCP server stopped. Its transcript is there by then, so a
//! subagent's run the record does not hold is a candidate run too.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::Path;
use std::{fs, io};

use administration::AdminError;
use administration::join::{self, LeftOut};
use administration::node::ThisNode;
use ingest::run::{Defaults, RunKey, subagents};
use record::id::{RoomId, WriterId};
use restore_block::RunRooms;
use store::{IngestedRun, Store};

use super::At;

/// The rooms a restore block is about, and what may be missing among them,
/// for the caller to count (I6).
#[derive(Debug)]
pub(super) struct Found {
    pub rooms: RunRooms,
    /// How many joins were left out that may be a candidate run's.
    pub joins_left_out: usize,
    /// How many harness sessions' subagents could not be listed.
    pub subagents_unlisted: usize,
}

/// The rooms a block at `at` is about, for a hook of `harness_session`:
/// those every candidate run has had a seat in, whose pins restore, and
/// those only some of them has, a room a join left out may be of included.
pub(super) fn run_rooms(
    store: &Store,
    node: ThisNode,
    at: At,
    harness_session: Option<&str>,
) -> Result<Found, AdminError> {
    let runs = match harness_session {
        Some(name) => store.runs_of(name)?,
        None => store.ingested_runs()?,
    };
    let mut seats = Vec::new();
    for writers in candidate_runs(&runs, at, harness_session) {
        seats.push(join::personal_room_seats(store, node, &writers)?);
    }
    let every = seats.iter().flatten().copied().collect();
    let (joined, left_out) = join::readable_joined_seats(store, node, &every)?;
    for join in &left_out {
        tracing::warn!(why = %join, "leave a run's join out");
    }
    let rooms: Vec<BTreeSet<RoomId>> = seats
        .iter()
        .map(|run| {
            let of_run = joined
                .iter()
                .filter(|j| run.contains(&j.personal_room_seat));
            of_run.map(|j| j.room).collect()
        })
        .collect();
    let (mut seated, mut of_some_runs): (BTreeSet<RoomId>, _) = joined
        .iter()
        .map(|j| j.room)
        .partition(|room| rooms.iter().all(|of_run| of_run.contains(room)));
    // A run the record does not hold has joined no room: it can only take
    // a room from the ones every candidate run has had a seat in (I3). A
    // directory that cannot be listed is told even with none of those (I6).
    let subagents = match harness_session {
        Some(_) if at == At::Compaction => subagents_not_in_record(&runs),
        _ => Subagents::default(),
    };
    if subagents.not_in_record {
        of_some_runs.append(&mut seated);
    }
    // A join left out may be a candidate run's, so its room's pins are
    // named (I3).
    let may_be = left_out.iter().filter_map(LeftOut::room);
    of_some_runs.extend(may_be.filter(|room| !seated.contains(room)));

    let rooms = RunRooms {
        personal: node.personal_room,
        seated,
        // Empty until REC-02's restore-block step, which finds the rooms of an
        // agent's earlier runs, ships. Without it nothing tells those rooms
        // here, so `@PIN-03`, `@PIN-08` and `@PIN-10` stay `@pending`.
        earlier: BTreeSet::new(),
        of_some_runs,
    };

    Ok(Found {
        rooms,
        joins_left_out: left_out.len(),
        subagents_unlisted: subagents.unlisted,
    })
}

/// The writers of each run of `runs`, those of `harness_session` in the
/// record, that a block at `at` may be for. At a start and on a prompt
/// that is the main agent's alone, which may not be in the record yet;
/// after a compaction it is every one. A hook that names no harness
/// session may be of any run the record holds, or of one it does not hold
/// yet: that one has joined no other room, so each other room's pins are
/// then named and none of them restores (I3).
fn candidate_runs(
    runs: &[IngestedRun],
    at: At,
    harness_session: Option<&str>,
) -> Vec<Vec<WriterId>> {
    let any = at == At::Compaction || harness_session.is_none();
    let main = harness_session.unwrap_or_default().to_owned();
    let mut writers = BTreeMap::from([(main, Vec::new())]);
    for run in runs.iter().filter(|r| any || r.agent_id.is_none()) {
        let of_run = writers.entry(run.run_name()).or_default();
        of_run.push(run.writer);
    }

    writers.into_values().collect()
}

/// What the subagents' directories of a harness session tell of its runs.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Subagents {
    /// Whether one has the transcript of a run the record does not hold, or
    /// may have.
    not_in_record: bool,
    /// How many cannot be listed.
    unlisted: usize,
}

/// Whether a harness session of `runs` has the transcript of a subagent
/// none of them is the run of. One whose subagents' directory cannot be
/// listed may have.
fn subagents_not_in_record(runs: &[IngestedRun]) -> Subagents {
    let recorded: BTreeSet<RunKey> = runs.iter().map(key).collect();
    let main = runs.iter().filter(|r| r.agent_id.is_none());
    let directories: BTreeSet<_> = main.map(|r| subagents(Path::new(&r.path))).collect();
    let mut told = Subagents::default();
    for directory in directories {
        match transcripts(&directory) {
            Ok(found) => told.not_in_record |= found.iter().any(|run| !recorded.contains(run)),
            Err(error) => {
                tracing::warn!(error = %error, "list a harness session's subagents");
                told.not_in_record = true;
                told.unlisted += 1;
            }
        }
    }

    told
}

/// The run of `run`, as its transcript names it.
fn key(run: &IngestedRun) -> RunKey {
    RunKey {
        agent_id: run.agent_id.clone(),
        harness_session: run.harness_session.clone(),
    }
}

/// The run of each transcript in `directory`; none without one.
fn transcripts(directory: &Path) -> io::Result<Vec<RunKey>> {
    let listing = match fs::read_dir(directory) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        listing => listing?,
    };
    let mut found = Vec::new();
    for entry in listing {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "jsonl") {
            found.push(Defaults::of(&path).own());
        }
    }

    Ok(found)
}

#[cfg(test)]
mod tests;
