//! What `parinn status` and `parinn verify` say of the store's segments
//! (REC-19, ADM-05): each writer chain that ended without a closed
//! segment, and each segment refused as of a format
//! version this parinn does not support; and the refusal of such a
//! segment, audited each time and recorded once per writer (REC-21).

use std::io::Write;

use administration::home::Home;
use administration::node::Node;
use audit::entry::{Counter, Kind, Occurrence};
use key::random::{Entropy, OsEntropy, draw};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use serde_json::{Value, json};
use store::{NewEvent, Segment, Store, StoreError};

use crate::Context;

/// The typed reason a segment refusal event carries for a segment of an
/// unsupported format version (REC-21).
pub(crate) const UNSUPPORTED_VERSION: &str = "unsupported format version";

/// Refuses each segment of `store` whose format version this parinn
/// does not support, for `operation`: each is audited and counted (I6),
/// naming its format version, and named on `stderr`. No segment is
/// rewritten. Returns the refused segments.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub(crate) fn refuse(
    ctx: &Context,
    store: &Store,
    operation: &'static str,
    stderr: &mut dyn Write,
) -> Result<Vec<Segment>, StoreError> {
    let refused = store.unsupported_segments()?;
    for s in &refused {
        let key = format!(
            "{}:{}-{}:format-{}",
            s.writer, s.first, s.last, s.format_version
        );
        let occurrence = Occurrence::Keyed {
            kind: Kind::Rejected,
            counter: Counter::SegmentRefused,
            operation,
            detail: "refused a segment of an unsupported format version",
            key: &key,
        };
        if let Err(e) = ctx.audit(&occurrence) {
            let _ = writeln!(stderr, "parinn {operation}: audit the refusal: {e}");
        }
    }

    Ok(refused)
}

/// Records in `node`'s device seat a segment refusal event for each
/// writer of `refused` that has none for this reason yet, carrying the
/// writer id, the refused seq range, the segment's digest and the typed
/// reason alone. A refusal that cannot be recorded, as when the device
/// seat's own segment is refused, is named on `stderr`; its audit entry
/// stands (I6).
pub(crate) fn record_refusals(
    store: &mut Store,
    node: &Node,
    refused: &[Segment],
    operation: &'static str,
    stderr: &mut dyn Write,
) {
    for segment in refused {
        if let Err(e) = record_refusal(store, node, segment, &mut OsEntropy) {
            let _ = writeln!(
                stderr,
                "parinn {operation}: record the refusal of {segment}: {e}"
            );
        }
    }
}

/// Appends the segment refusal event of `segment` unless its writer has
/// one for this reason.
fn record_refusal(
    store: &mut Store,
    node: &Node,
    segment: &Segment,
    entropy: &mut dyn Entropy,
) -> Result<(), Box<dyn std::error::Error>> {
    let writer = segment.writer.to_string();
    let content = json!({
        "writer": writer,
        "first": segment.first.get(),
        "last": segment.last.get(),
        "digest": store.segment_digest(segment)?.to_string(),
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

    Ok(())
}

/// The segments `parinn status` reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SegmentsStatus {
    /// The schema version the store was made with.
    pub(crate) schema_version: u32,
    /// Each writer's open segment.
    pub(crate) open: Vec<Segment>,
    /// Each segment of an unsupported format version, refused.
    pub(crate) unsupported: Vec<Segment>,
}

/// The segments of the store in `home`, read without changing it; none
/// while there is no store.
///
/// # Errors
///
/// Fails when the store cannot be read, or is of a newer schema version.
pub(crate) fn read(home: &Home) -> Result<Option<SegmentsStatus>, StoreError> {
    let path = home.store();
    if !path.exists() {
        return Ok(None);
    }
    // A store its first opener was stopped before it made a schema in,
    // such as a hook handler past its hook budget, holds nothing yet.
    let Some(store) = Store::open_read_only_made(&path)? else {
        return Ok(None);
    };

    Ok(Some(SegmentsStatus {
        schema_version: store.schema_version()?,
        open: store.open_segments()?,
        unsupported: store.unsupported_segments()?,
    }))
}

impl SegmentsStatus {
    /// The segments as `parinn status --json` shows them.
    pub(crate) fn json(&self) -> Value {
        let unsupported: Vec<Value> = self
            .unsupported
            .iter()
            .map(|s| {
                let mut v = range_json(s);
                v["format_version"] = json!(s.format_version);
                v
            })
            .collect();

        json!({"open": open_json(&self.open), "unsupported": unsupported})
    }

    /// The lines `parinn status` shows: none while every segment closed
    /// and none is unsupported.
    pub(crate) fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.open.is_empty() {
            lines.push(format!(
                "writer chains ended without a closed segment: {}",
                open_list(&self.open)
            ));
        }
        lines.extend(
            self.unsupported
                .iter()
                .map(|s| format!("refused: {}", StoreError::UnsupportedSegment(s.clone()))),
        );

        lines
    }
}

/// Each open segment, as `parinn verify --json` and `parinn status --json`
/// show it.
pub(crate) fn open_json(open: &[Segment]) -> Value {
    open.iter().map(range_json).collect()
}

/// A segment's writer and range.
fn range_json(s: &Segment) -> Value {
    json!({"writer": s.writer.to_string(), "first": s.first.get(), "last": s.last.get()})
}

/// Each open segment's writer and range, for a line of text.
pub(crate) fn open_list(open: &[Segment]) -> String {
    open.iter()
        .map(|s| format!("{} (seq {} to {})", s.writer, s.first, s.last))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests;
