//! A store this parinn refuses: one of another schema version, or of a
//! record header field set or encoding it does not write (ADM-05), or one
//! holding a digest of a hash it does not record (REC-31). What opens the
//! store names the refusal in what it says, and audits and counts it here
//! (I6); the store stays as it was. A node's start that fails for another
//! cause is logged, audited and counted here as well (OPS-01).

use audit::entry::{Counter, Kind, Occurrence};
use store::StoreError;

use crate::Context;

/// The operation of an entry a node's start leaves.
const START: &str = "start";

/// Whether `e` refuses the store for its schema version or format,
/// rather than failing to read it.
pub(crate) fn is_refusal(e: &StoreError) -> bool {
    matches!(
        e,
        StoreError::Format { .. } | StoreError::Newer { .. } | StoreError::Older { .. }
    )
}

/// The entry for a store `operation` refused for its schema version or
/// format.
pub(crate) fn occurrence(operation: &'static str) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind: Kind::Rejected,
        counter: Counter::StoreFormatRefused,
        operation,
        detail: "the store's schema version or format is not one this parinn opens",
    }
}

/// The entry for a record digest `operation` refused, as it is of a hash
/// the store does not record.
pub(crate) fn digest(operation: &'static str) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind: Kind::Rejected,
        counter: Counter::DigestRefused,
        operation,
        detail: "a stored digest of the record is of a hash the store does not record",
    }
}

/// The entry for what `operation` refused of the store when it failed
/// for `e`; none when `e` refuses nothing.
pub(crate) fn refusal(operation: &'static str, e: &StoreError) -> Option<Occurrence<'static>> {
    match e {
        StoreError::Digest { .. } => Some(digest(operation)),
        e => is_refusal(e).then(|| occurrence(operation)),
    }
}

/// The entry for a node that could not start for `cause`, which has no
/// counter of its own. Only the log is told the cause, redacted (SEC-08).
pub(crate) fn start_failed(cause: &dyn std::fmt::Display) -> Occurrence<'static> {
    tracing::warn!(cause = cause.to_string().as_str(), "node start failed");

    Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::NodeStartFailed,
        operation: START,
        detail: "the node could not start",
    }
}

/// Why `operation`, which only reads the store, could not. A refusal is
/// audited and counted; that the store does not open or read is said alone.
pub(crate) fn failure_text(ctx: &Context, operation: &'static str, e: &StoreError) -> String {
    match refusal(operation, e) {
        Some(refusal) => audited_text(ctx, e, &refusal, "the refusal"),
        None => e.to_string(),
    }
}

/// Why the node could not start over its store. It is audited and counted
/// whatever the cause: a refusal as one, anything else as a failed start.
pub(crate) fn start_failure_text(ctx: &Context, e: &StoreError) -> String {
    match refusal(START, e) {
        Some(refusal) => audited_text(ctx, e, &refusal, "the refusal"),
        None => audited_text(ctx, e, &start_failed(e), "the node's start"),
    }
}

/// The text of `e`, once `entry` is audited. When the audit log takes no
/// entry the text says so, and that the entry was to tell of `what`.
fn audited_text(ctx: &Context, e: &StoreError, entry: &Occurrence, what: &str) -> String {
    match ctx.audit(entry) {
        Ok(_) => e.to_string(),
        Err(unaudited) => format!("{e}; audit {what}: {unaudited}"),
    }
}

#[cfg(test)]
mod tests;
