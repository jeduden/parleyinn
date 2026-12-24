//! The refused segments (REC-21): a writer's first segment refused for a
//! reason is recorded once as a segment refusal event in the node's
//! device seat. Every node start and every hook handler that opens the
//! store records one of an unsupported format version, so it is there
//! before any append to that writer is refused. The command that makes a
//! backup restore records the ones refused of the copy, not the carrying
//! out of its plan (ADM-06, PEER-10).

use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::digest::RecordDigest;
use record::event::{EventKind, Provenance};
use record::id::WriterId;
use serde_json::{Value, json};
use store::{NewEvent, Segment, Store, StoreError};

use crate::AdminError;
use crate::home::Home;
use crate::node::Node;

/// Why a segment was refused: the typed reason its segment refusal event
/// carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentRefusalReason {
    /// It is of a format version this parinn does not support (ADM-05).
    UnsupportedVersion,
    /// It holds events this node does not hold, of a writer whose seat
    /// this node's device key certified. A backup restore refuses one
    /// until it can start a new seat and writer for it (ADM-06); PRV-09
    /// exempts the writers a backup restore reinstates.
    ClaimsWriterOfThisNode,
    /// It holds an event that differs from the one this node holds at
    /// its address (PEER-10).
    SecondEventAtOneSeq,
}

impl SegmentRefusalReason {
    /// The reason as the event holds it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnsupportedVersion => "unsupported format version",
            Self::ClaimsWriterOfThisNode => "claims a writer of this node",
            Self::SecondEventAtOneSeq => "second event at one seq",
        }
    }
}

/// A segment this node refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedSegment {
    pub segment: Segment,
    /// The segment's digest, as the store that offers it has it.
    pub digest: RecordDigest,
    pub reason: SegmentRefusalReason,
}

impl RefusedSegment {
    /// `segment` of `offered`, refused for `reason`.
    ///
    /// # Errors
    ///
    /// Fails when `offered` cannot be read.
    pub fn new(
        offered: &Store,
        segment: Segment,
        reason: SegmentRefusalReason,
    ) -> Result<Self, StoreError> {
        Ok(Self {
            digest: offered.segment_digest(&segment)?,
            segment,
            reason,
        })
    }
}

/// [`record`] in the node of `home`, which is looked for, its device key
/// read, only when `store` holds a segment to record.
///
/// # Errors
///
/// As [`record`], and when the node cannot be found.
pub fn record_in(
    home: &Home,
    store: &mut Store,
    entropy: &mut dyn Entropy,
) -> Result<(), AdminError> {
    if store.unsupported_segments()?.is_empty() {
        return Ok(());
    }

    record(store, &Node::find(home, store)?, entropy)
}

/// Records in `node`'s device seat a segment refusal event for each
/// writer holding a segment of an unsupported format version and no
/// such event for this reason yet.
///
/// # Errors
///
/// Fails when the store cannot be read or the event cannot be appended,
/// as when the device seat's own segment is refused.
pub fn record(store: &mut Store, node: &Node, entropy: &mut dyn Entropy) -> Result<(), AdminError> {
    let device = node.device_writer();
    let reason = SegmentRefusalReason::UnsupportedVersion;
    for segment in store.unsupported_segments()? {
        // The digest reads the segment's every event, so it is taken
        // only for a refusal not recorded yet.
        let same = refuses(segment.writer, reason);
        if store.holds_event(device, EventKind::SegmentRefusal, &same)? {
            continue;
        }
        let refused = RefusedSegment::new(store, segment, reason)?;
        record_one(store, device, &refused, entropy)?;
    }

    Ok(())
}

/// Records `refused` in the log of `device`, this node's device seat's
/// writer, as a segment refusal event carrying the writer id, the refused
/// seq range, the segment's digest and the typed reason alone, unless one
/// for that writer and reason stands there. Whether it recorded one: a
/// later refusal of the writer for the reason is only counted and audited
/// (REC-21).
///
/// # Errors
///
/// Fails, recording nothing, when no commitment key can be drawn or the
/// store fails.
pub fn record_one(
    store: &mut Store,
    device: WriterId,
    refused: &RefusedSegment,
    entropy: &mut dyn Entropy,
) -> Result<bool, AdminError> {
    let RefusedSegment {
        segment,
        digest,
        reason,
    } = refused;
    let event = NewEvent {
        kind: EventKind::SegmentRefusal,
        provenance: Provenance::Structural,
        content: json!({
            "writer": segment.writer.to_string(),
            "first": segment.first.get(),
            "last": segment.last.get(),
            "digest": digest.to_string(),
            "reason": reason.as_str(),
        }),
        commitment_key: CommitmentKey::from_bytes(draw(entropy)?),
        transcript_timestamp: None,
    };
    let recorded = store.append_once(device, event, &refuses(segment.writer, *reason))?;

    Ok(recorded.is_some())
}

/// Whether a segment refusal event's content refuses `writer` for
/// `reason`.
fn refuses(writer: WriterId, reason: SegmentRefusalReason) -> impl Fn(&Value) -> bool {
    let writer = writer.to_string();

    move |held| held["writer"] == writer.as_str() && held["reason"] == reason.as_str()
}

#[cfg(test)]
mod tests;
