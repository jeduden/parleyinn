//! A backup restore (ADM-06): what of a copy this node reinstates as
//! received events, what it refuses, and what it records.

mod per_writer;
mod refusal;

use record::chain::Link;
use store::{Reinstated, Store};

pub use refusal::Refusal;

use crate::node::Node;
use crate::refused_segment::RefusedSegment;
use crate::verify::{Report, VerifyError, verify};
use crate::{AdminError, origin, pin};

/// What a backup restore does with a copy, before it does any of it: what
/// the principal confirms.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// The seats this node lacks and the ranges of events after its newest
    /// of each writer.
    pub reinstated: Reinstated,
    /// How many events the ranges of `reinstated` hold.
    pub events: u64,
    /// How many events of the copy this node holds already.
    pub already_held: u64,
    /// The first refused segment of each writer that is refused.
    pub refused_segments: Vec<RefusedSegment>,
    /// The copy's links of the writers refused for a second event at one
    /// seq, for the store to record what differs (PEER-10).
    pub offered: Vec<Link>,
    /// The pins of the copy that qualify where it was taken and will not
    /// restore here: a pin restores on the node of the principal's own
    /// device seat alone (PIN-06).
    pub pins_not_restoring: Vec<pin::Pin>,
}

/// The outcome of planning a backup restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Planned {
    Ready(Box<Plan>),
    /// Every cause that refuses it whole.
    Refused(Vec<Refusal>),
}

/// Plans the backup restore of `copy`, which [`verify_copy`] passed, into
/// `store`, the store of `node`. It writes nothing.
///
/// # Errors
///
/// Fails when either store does, or when the copy holds a writer with no
/// seat or an event in no segment, which no copy that passed does.
pub fn plan(store: &Store, node: &Node, copy: &Store) -> Result<Planned, AdminError> {
    let sorted = per_writer::sort(store, node, copy)?;
    if !sorted.refusals.is_empty() {
        return Ok(Planned::Refused(sorted.refusals));
    }

    Ok(Planned::Ready(Box::new(sorted.plan)))
}

/// Checks `copy`, a backup's store, before anything else of it is read
/// (ADM-06): that it holds no schema object this parinn does not ship,
/// then its whole record against the device key of the node it was taken
/// of. That node is one whose device seat holds its device key's
/// inception; a copy holds a device seat of another node too once its
/// node reinstated a backup itself, so each one's key is tried, and the
/// copy passes with the first that verifies it.
///
/// # Errors
///
/// Fails with the first failure under the first key, or as a missing
/// genesis when no device seat holds an inception.
pub fn verify_copy(copy: &Store) -> Result<Report, VerifyError> {
    let objects = copy.foreign_schema_objects()?;
    if !objects.is_empty() {
        return Err(VerifyError::Unshipped { objects });
    }
    let mut first = None;
    for key in origin::device_keys(copy)? {
        match verify(copy, &key) {
            Ok(report) => return Ok(report),
            Err(e) => first = first.or(Some(e)),
        }
    }

    Err(first.unwrap_or(VerifyError::Genesis(
        "no device seat of the copy holds the inception of the device key that certified it",
    )))
}

#[cfg(test)]
mod tests;
