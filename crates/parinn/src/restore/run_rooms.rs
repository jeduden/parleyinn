//! The rooms of the run a restore block is for (PIN-10), as the record
//! has them.
//!
//! A hook names its harness session alone. After a compaction the block
//! may so be for any of that harness session's runs, its candidate runs:
//! no hook input or transcript names the run that compacts (ASM-06). No
//! run records a sandbox state yet, so no transcript line ends that
//! ambiguity either once a subagent's run is in the record (INJ-05,
//! PRV-08).

use std::collections::{BTreeMap, BTreeSet};

use administration::AdminError;
use administration::join;
use administration::node::ThisNode;
use record::id::{RoomId, WriterId};
use restore_block::RunRooms;
use store::{Store, StoreError};

use super::At;

/// The rooms a block at `at` is about, for a hook of `harness_session`:
/// those every candidate run has had a seat in, whose pins restore, and
/// those only some of them has.
pub(super) fn run_rooms(
    store: &Store,
    node: ThisNode,
    at: At,
    harness_session: Option<&str>,
) -> Result<RunRooms, AdminError> {
    let mut seats = Vec::new();
    for writers in candidate_runs(store, at, harness_session)? {
        seats.push(join::personal_room_seats(store, node, &writers)?);
    }
    let every = seats.iter().flatten().copied().collect();
    let joined = join::joined_seats(store, node, &every)?;
    let rooms: Vec<BTreeSet<RoomId>> = seats
        .iter()
        .map(|run| {
            let of_run = joined
                .iter()
                .filter(|j| run.contains(&j.personal_room_seat));
            of_run.map(|j| j.room).collect()
        })
        .collect();
    let (seated, of_some_runs) = joined
        .iter()
        .map(|j| j.room)
        .partition(|room| rooms.iter().all(|of_run| of_run.contains(room)));

    Ok(RunRooms {
        personal: node.personal_room,
        seated,
        // REC-02 restores the rooms of an agent's earlier runs.
        earlier: BTreeSet::new(),
        of_some_runs,
    })
}

/// The writers of each run a block at `at` may be for. At a start and on
/// a prompt that is the main agent's alone, which may not be in the
/// record yet; after a compaction it is every run of `harness_session`
/// in the record. A hook that names no harness session may be of any run
/// the record holds.
fn candidate_runs(
    store: &Store,
    at: At,
    harness_session: Option<&str>,
) -> Result<Vec<Vec<WriterId>>, StoreError> {
    let runs = match harness_session {
        Some(name) => store.runs_of(name)?,
        None => store.ingested_runs()?,
    };
    let any = at == At::Compaction || harness_session.is_none();
    let main = harness_session.unwrap_or_default().to_owned();
    let mut writers = BTreeMap::from([(main, Vec::new())]);
    for run in runs.iter().filter(|r| any || r.agent_id.is_none()) {
        let of_run = writers.entry(run.run_name()).or_default();
        of_run.push(run.writer);
    }

    Ok(writers.into_values().collect())
}

#[cfg(test)]
mod tests;
