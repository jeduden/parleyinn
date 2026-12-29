//! What a backup restore writes, and records of what it wrote.

use std::fmt;

use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::digest::RecordDigest;
use record::event::{EventKind, Provenance};
use record::id::Address;
use serde_json::json;
use store::{NewEvent, Owing, PayloadsLeft, Reinstate, Store, StoreError};

use super::{Plan, Refusal, causes, named};
use crate::AdminError;
use crate::act::{self, Act};
use crate::node::Node;
use crate::origin::Origin;
use crate::verify::{VerifyError, verify};

/// What a backup restore recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// The principal act.
    pub act: Address,
    /// The arrival events, in the order of the plan's ranges: one for each
    /// but those that hold arrival events alone.
    pub arrivals: Vec<Address>,
}

impl Done {
    /// What `recorded`, the addresses of what [`to_record`] made, names.
    fn of(recorded: Vec<Address>) -> Result<Self, AdminError> {
        let mut recorded = recorded.into_iter();
        let no_act = AdminError::Node("the store recorded no principal act");

        Ok(Self {
            act: recorded.next().ok_or(no_act)?,
            arrivals: recorded.collect(),
        })
    }
}

/// Why a plan was not carried out, and what stayed of it all the same:
/// nothing of it is in the record.
#[derive(Debug)]
pub struct NotCarriedOut {
    pub why: Stopped,
    /// Payloads it wrote and could not remove, which hold content of the
    /// copy in this home.
    pub payloads_left: Option<Box<PayloadsLeft>>,
}

/// What stopped a backup restore.
#[derive(Debug)]
pub enum Stopped {
    /// The causes that refuse it since it was planned: a purge or a
    /// quarantine act taken here, or a writer that took a search index
    /// slot.
    Refused(Vec<Refusal>),
    /// The copy does not hold this range as it did when it was planned.
    CopyChanged(Reinstate),
    /// The home would not pass `verify` with what was reinstated in it.
    Unverified(VerifyError),
    /// The copy or the store failed, or no commitment key was drawn.
    Failed(AdminError),
}

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(causes) => {
                let causes: Vec<_> = causes.iter().map(ToString::to_string).collect();
                write!(f, "refused since it was planned: {}", causes.join("; "))
            }
            Self::CopyChanged(range) => write!(
                f,
                "the copy changed since this backup restore was planned, in {}: run parinn \
                 backup restore again",
                named(range)
            ),
            Self::Unverified(e) => write!(f, "{e}"),
            Self::Failed(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Stopped {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Refused(_) | Self::CopyChanged(_) => None,
            Self::Unverified(e) => e.source(),
            Self::Failed(e) => e.source(),
        }
    }
}

impl From<AdminError> for Stopped {
    fn from(e: AdminError) -> Self {
        Self::Failed(e)
    }
}

impl From<StoreError> for Stopped {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::SlotHeld { writer, with } => {
                Self::Refused(vec![Refusal::SharedIndexSlot { writer, with }])
            }
            e => Self::Failed(e.into()),
        }
    }
}

impl From<VerifyError> for Stopped {
    /// A store that failed while it was verified shows nothing wrong with
    /// the record in it.
    fn from(e: VerifyError) -> Self {
        match e {
            VerifyError::Store(e) => Self::Failed(e.into()),
            e => Self::Unverified(e),
        }
    }
}

/// Carries out `plan`, which [`plan`](super::plan) made of `copy` for this
/// node: the seats and events it reinstates, then the principal act and an
/// arrival event for each range in `node`'s device seat, in one
/// transaction that commits only when the home passes `verify` with all
/// of it in (ADM-06, PRV-13). The act owes the audit log each entry of
/// `owed`, in that transaction (OPS-07). It records no refused segment:
/// the caller does (REC-21).
///
/// # Errors
///
/// Fails, changing nothing in the record, as [`Stopped`] says: when
/// `plan` reinstates nothing too, and when the store holds an event of a
/// range already.
pub fn carry_out(
    store: &mut Store,
    node: &Node,
    copy: &Store,
    plan: &Plan,
    owed: &[Owing],
    entropy: &mut dyn Entropy,
) -> Result<Done, NotCarriedOut> {
    let wrote_nothing = |why| NotCarriedOut {
        why,
        payloads_left: None,
    };
    let record = to_record(copy, plan, entropy).map_err(wrote_nothing)?;
    let taken = &plan.reinstated;
    let check = |home: &Store| {
        // What was reinstated is what was planned, whatever became of the
        // copy since it was read above.
        unchanged(home, plan)?;
        let causes = causes::acts_here(home, node, copy, taken)?;
        if !causes.is_empty() {
            return Err(Stopped::Refused(causes));
        }

        Ok(verify(home, &node.device().public()).map(drop)?)
    };
    let recorded = store
        .reinstate(copy, taken, node.device_writer(), &record, owed, check)
        .map_err(|e| NotCarriedOut {
            why: e.why,
            payloads_left: e.left.map(Box::new),
        })?;

    Done::of(recorded).map_err(|e| wrote_nothing(e.into()))
}

/// What carrying out `plan` records: the principal act, then the arrival
/// events.
fn to_record(
    copy: &Store,
    plan: &Plan,
    entropy: &mut dyn Entropy,
) -> Result<Vec<NewEvent>, Stopped> {
    if plan.reinstates_nothing() {
        return Err(AdminError::Node("the copy holds nothing to reinstate").into());
    }
    unchanged(copy, plan)?;
    let ranges = plan.ranges();
    let mut record = vec![act::event(&Act::BackupRestore { ranges }, entropy)?];
    for (range, headers) in plan.reinstated.ranges.iter().zip(&plan.headers) {
        record.extend(arrival(copy, range, headers, entropy)?);
    }

    Ok(record)
}

/// Checks that `store` holds each range of `plan` as the copy did when it
/// was planned, by the digest of its chained headers.
fn unchanged(store: &Store, plan: &Plan) -> Result<(), Stopped> {
    for (n, range) in plan.reinstated.ranges.iter().enumerate() {
        let found = store.headers_digest(range.writer, range.first, range.last)?;
        if plan.headers.get(n) != Some(&found) {
            return Err(Stopped::CopyChanged(*range));
        }
    }

    Ok(())
}

/// The arrival event of `range`, reinstated from `copy` (PRV-13): the
/// range, `headers`, the digest of its chained headers, and the way it
/// came, never its content. A range of arrival events alone causes none.
fn arrival(
    copy: &Store,
    range: &Reinstate,
    headers: &RecordDigest,
    entropy: &mut dyn Entropy,
) -> Result<Option<NewEvent>, AdminError> {
    let events = copy.range_events(range.writer, range.first, range.last)?;
    if events.iter().all(|e| e.kind == EventKind::Arrival) {
        return Ok(None);
    }

    Ok(Some(NewEvent {
        kind: EventKind::Arrival,
        provenance: Provenance::Structural,
        content: json!({
            "writer": range.writer.to_string(),
            "first": range.first.get(),
            "last": range.last.get(),
            "headers": headers.to_string(),
            "arrived": Origin::Peer.as_str(),
        }),
        commitment_key: CommitmentKey::from_bytes(draw(entropy)?),
        transcript_timestamp: None,
    }))
}

#[cfg(test)]
mod tests;
