//! The refused segments (REC-21): a writer's first segment refused for a
//! reason is recorded once as a segment refusal event in the node's
//! device seat. Every node start and every hook handler that opens the
//! store records it, so it is there before any append to that writer is
//! refused.

use key::random::{Entropy, draw};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use serde_json::{Value, json};
use store::{NewEvent, Store};

use crate::AdminError;
use crate::home::Home;
use crate::node::Node;

/// The typed reason of a segment of an unsupported format version.
const UNSUPPORTED_VERSION: &str = "unsupported format version";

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
        let same = |held: &Value| {
            held["writer"] == writer.as_str() && held["reason"] == UNSUPPORTED_VERSION
        };
        // The digest reads the segment's every event, so it is taken
        // only for a refusal not recorded yet.
        if store.holds_event(node.device_writer(), EventKind::SegmentRefusal, &same)? {
            continue;
        }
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
        store.append_once(node.device_writer(), event, &same)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests;
