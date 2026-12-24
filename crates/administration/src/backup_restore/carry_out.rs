//! What a backup restore writes, and records of what it wrote.

use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::Address;
use serde_json::json;
use store::{NewEvent, Reinstate, Store, StoreError};

use super::{Plan, causes};
use crate::AdminError;
use crate::act::{self, Act};
use crate::node::Node;
use crate::origin::Origin;
use crate::verify::{VerifyError, verify};

/// Why a plan is not carried out that a purge or a quarantine act taken
/// here since would refuse.
const ACTED: &str = "a purge or quarantine act taken here since it was planned refuses this backup restore: run parinn backup restore again";

/// What a backup restore recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// The principal act.
    pub act: Address,
    /// The arrival events, in the order of the plan's ranges: one for each
    /// but those that hold arrival events alone.
    pub arrivals: Vec<Address>,
}

/// Why the transaction of a backup restore was rolled back.
enum Stopped {
    Failed(AdminError),
    /// The home would not pass `verify` with what was reinstated in it.
    Unverified(VerifyError),
}

impl From<StoreError> for Stopped {
    fn from(e: StoreError) -> Self {
        Self::Failed(e.into())
    }
}

impl From<AdminError> for Stopped {
    fn from(e: AdminError) -> Self {
        Self::Failed(e)
    }
}

/// Carries out `plan`, which [`plan`](super::plan) made of `copy` for this
/// node: the seats and events it reinstates, then the principal act and an
/// arrival event for each range in `node`'s device seat, in one
/// transaction that commits only when the home passes `verify` with all
/// of it in (ADM-06, PRV-13).
///
/// # Errors
///
/// Fails, changing nothing in the record, when `plan` reinstates nothing,
/// when no commitment key can be drawn, when the copy or the store fails,
/// when the store holds an event of a range already, or when a purge or
/// quarantine act taken since `plan` was made refuses it. The inner error
/// is what `verify` finds wrong with the home, which is then left as it
/// was too.
pub fn carry_out(
    store: &mut Store,
    node: &Node,
    copy: &Store,
    plan: &Plan,
    entropy: &mut dyn Entropy,
) -> Result<Result<Done, VerifyError>, AdminError> {
    if plan.reinstates_nothing() {
        return Err(AdminError::Node("the copy holds nothing to reinstate"));
    }
    let taken = &plan.reinstated;
    let ranges = plan.ranges();
    let mut record = vec![act::event(&Act::BackupRestore { ranges }, entropy)?];
    for range in &taken.ranges {
        record.extend(arrival(copy, range, entropy)?);
    }
    let check = |home: &Store| {
        if !causes::acts_here(home, node, copy, taken)?.is_empty() {
            return Err(AdminError::Node(ACTED).into());
        }
        let verified = verify(home, &node.device().public());

        verified.map(drop).map_err(Stopped::Unverified)
    };
    let recorded = match store.reinstate(copy, taken, node.device_writer(), &record, check) {
        Ok(recorded) => recorded,
        Err(Stopped::Unverified(e)) => return Ok(Err(e)),
        Err(Stopped::Failed(e)) => return Err(e),
    };
    let mut recorded = recorded.into_iter();
    let act = recorded
        .next()
        .ok_or(AdminError::Node("the store recorded no principal act"))?;

    Ok(Ok(Done {
        act,
        arrivals: recorded.collect(),
    }))
}

/// The arrival event of `range`, reinstated from `copy` (PRV-13): the
/// range, the digest of its chained headers and the way it came, never
/// its content. A range of arrival events alone causes none.
fn arrival(
    copy: &Store,
    range: &Reinstate,
    entropy: &mut dyn Entropy,
) -> Result<Option<NewEvent>, AdminError> {
    let Reinstate {
        writer,
        first,
        last,
    } = *range;
    let events = copy.range_events(writer, first, last)?;
    if events.iter().all(|e| e.kind == EventKind::Arrival) {
        return Ok(None);
    }

    Ok(Some(NewEvent {
        kind: EventKind::Arrival,
        provenance: Provenance::Structural,
        content: json!({
            "writer": writer.to_string(),
            "first": first.get(),
            "last": last.get(),
            "headers": copy.headers_digest(writer, first, last)?.to_string(),
            "arrived": Origin::Peer.as_str(),
        }),
        commitment_key: CommitmentKey::from_bytes(draw(entropy)?),
        transcript_timestamp: None,
    }))
}

#[cfg(test)]
mod tests;
