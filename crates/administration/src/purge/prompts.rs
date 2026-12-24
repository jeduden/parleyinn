//! Which prompt commitments a purge erases besides those whose
//! `prompt_id` its events carry: each recorded inside its scope or time
//! window (SEC-31).

use std::collections::{BTreeMap, BTreeSet};

use record::event::Provenance;
use record::id::WriterId;
use store::{PromptCommitmentName, Store};

use super::Scope;
use crate::AdminError;
use crate::quarantine::utc_seconds;

/// The writers of each harness session's main runs, by harness session: a
/// prompt is typed to the main run.
///
/// # Errors
///
/// Fails when the store does.
pub(crate) fn main_writers(store: &Store) -> Result<BTreeMap<String, Vec<WriterId>>, AdminError> {
    let mut writers: BTreeMap<String, Vec<WriterId>> = BTreeMap::new();
    for run in store.ingested_runs()? {
        if run.agent_id.is_none() {
            writers
                .entry(run.harness_session)
                .or_default()
                .push(run.writer);
        }
    }

    Ok(writers)
}

/// The prompt commitments recorded inside `scope`, whose writers are
/// `writers`: those of each harness session one of them records the main
/// run of, those whose hook ran before a time window's end, and every one
/// for the `user` class, which is what they commit to. One of a harness
/// session whose main run no ingest recorded lies in no run, writer or
/// room yet, so only a time window or that class reaches it.
///
/// # Errors
///
/// Fails when the store does.
pub(super) fn inside(
    store: &Store,
    scope: &Scope,
    writers: &BTreeSet<WriterId>,
) -> Result<Vec<PromptCommitmentName>, AdminError> {
    let sessions = main_writers(store)?;
    let held = store
        .held_prompt_commitments()?
        .into_iter()
        .filter(|p| match scope {
            Scope::Run(_) | Scope::Writer(_) | Scope::Room(_) | Scope::Author(_) => sessions
                .get(&p.name.0)
                .is_some_and(|main| main.iter().any(|w| writers.contains(w))),
            Scope::Before(time) => utc_seconds(time)
                .and_then(|end| u64::try_from(end).ok())
                .zip(p.at)
                .is_some_and(|(end, at)| at < end),
            Scope::Provenance(class) => *class == Provenance::User,
        });

    Ok(held.map(|p| p.name).collect())
}

#[cfg(test)]
pub(crate) mod tests;
