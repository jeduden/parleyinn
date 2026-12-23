//! The deferred merge of closed segments (REC-25): after `parinn ingest`
//! and by the MCP server's live ingest, never by a hook handler, so no
//! hook budget pays for it.

use administration::home::Home;
use audit::entry::{Counter, Kind, Occurrence};
use store::{Store, StoreError};

use crate::Context;

/// Merges the closed segments of the store in `home` once `parinn ingest`
/// is done.
pub(crate) fn after_ingest(ctx: &Context, home: &Home) {
    let audit = |o: &Occurrence| {
        crate::logged("audit a segment merge failure", ctx.audit(o));
    };
    match Store::open(&home.store()) {
        Ok(mut store) => merge(&mut store, "ingest", &audit),
        Err(e) => failed(&e, "ingest", &audit),
    }
}

/// Merges `store`'s closed segments for `operation`; a merge that fails
/// is logged, and audited and counted through `audit` (I6), and stops
/// nothing (I9).
pub(crate) fn merge(store: &mut Store, operation: &'static str, audit: &dyn Fn(&Occurrence)) {
    if let Err(e) = store.merge_closed_segments() {
        failed(&e, operation, audit);
    }
}

/// Logs, audits and counts that the closed segments were not merged.
pub(crate) fn failed(e: &StoreError, operation: &'static str, audit: &dyn Fn(&Occurrence)) {
    crate::logged("merge closed segments", Err::<(), _>(e));
    audit(&Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::SegmentMergeFailed,
        operation,
        detail: "closed segments could not be merged: the store failed",
    });
}

#[cfg(test)]
mod tests;
