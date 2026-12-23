//! The refused segments (REC-21): a writer's first segment refused for a
//! reason is recorded once as a segment refusal event in the node's
//! device seat. Every node start records it, so it is there before any
//! append to that writer is refused.

use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use serde_json::json;
use store::{NewEvent, Store};

use crate::AdminError;
use crate::node::Node;

/// The typed reason of a segment of an unsupported format version.
const UNSUPPORTED_VERSION: &str = "unsupported format version";

/// Records in `node`'s device seat a segment refusal event for each
/// writer holding a segment of an unsupported format version and no
/// such event for this reason yet, carrying the writer id, the refused
/// seq range, the segment's digest and the typed reason alone.
///
/// # Errors
///
/// Fails when the store cannot be read or the event cannot be appended,
/// as when the device seat's own segment is refused.
pub fn record(store: &mut Store, node: &Node, entropy: &mut dyn Entropy) -> Result<(), AdminError> {
    for segment in store.unsupported_segments()? {
        let writer = segment.writer.to_string();
        let content = json!({
            "writer": writer,
            "first": segment.first.get(),
            "last": segment.last.get(),
            "digest": store.segment_digest(&segment)?.to_string(),
            "reason": UNSUPPORTED_VERSION,
        });
        let event = NewEvent {
            kind: EventKind::SegmentRefusal,
            provenance: Provenance::Structural,
            content,
            commitment_key: CommitmentKey::from_bytes(draw(entropy)?),
            transcript_timestamp: None,
        };
        store.append_once(node.device_writer(), event, &|held| {
            held["writer"] == writer.as_str() && held["reason"] == UNSUPPORTED_VERSION
        })?;
    }

    Ok(())
}

#[cfg(test)]
mod tests;
