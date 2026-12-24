//! A store this parinn refuses: one of another schema version, or of a
//! record header field set or encoding it does not write (ADM-05), or one
//! holding a digest of a hash it does not record (REC-31). What opens the
//! store names the refusal in what it says, and audits and counts it here
//! (I6); the store stays as it was.

use audit::entry::{Counter, Kind, Occurrence};
use store::StoreError;

use crate::Context;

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

/// Why `operation` could not open the store, for what reports a failure
/// by its text. A refusal is audited and counted, and the text says when
/// the audit log could not take its entry.
pub(crate) fn failure_text(ctx: &Context, operation: &'static str, e: &StoreError) -> String {
    let unaudited = refusal(operation, e).and_then(|refusal| ctx.audit(&refusal).err());

    unaudited.map_or_else(
        || e.to_string(),
        |unaudited| format!("{e}; audit the refusal: {unaudited}"),
    )
}

#[cfg(test)]
mod tests;
