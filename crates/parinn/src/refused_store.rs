//! A store this parinn refuses (ADM-05): one of another schema version,
//! or of a record header field set or encoding it does not write. What
//! opens the store names the refusal in what it says, and audits and
//! counts it here (I6); the store stays as it was.

use audit::entry::{Counter, Kind, Occurrence};
use store::StoreError;

use crate::Context;

/// Whether `e` refuses the store, rather than failing to read it.
pub(crate) fn is_refusal(e: &StoreError) -> bool {
    matches!(
        e,
        StoreError::Format { .. } | StoreError::Newer { .. } | StoreError::Older { .. }
    )
}

/// The entry for a store `operation` refused.
pub(crate) fn occurrence(operation: &'static str) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind: Kind::Rejected,
        counter: Counter::StoreFormatRefused,
        operation,
        detail: "the store's schema version or format is not one this parinn opens",
    }
}

/// Why `operation` could not open the store, for what reports a failure
/// by its text. A refusal is audited and counted, and the text says when
/// the audit log could not take its entry.
pub(crate) fn failure_text(ctx: &Context, operation: &'static str, e: &StoreError) -> String {
    let unaudited = is_refusal(e)
        .then(|| ctx.audit(&occurrence(operation)))
        .and_then(Result::err);

    unaudited.map_or_else(
        || e.to_string(),
        |unaudited| format!("{e}; audit the refusal: {unaudited}"),
    )
}

#[cfg(test)]
mod tests;
