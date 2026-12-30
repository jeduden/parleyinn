//! What tells a line recorded again (REC-04): the content of two lines
//! under one harness `uuid` is the same when they differ in nothing but
//! the fields a harness session writes into each of its lines. Ingest
//! tells a harness fork's repeated line and a rewritten transcript's by
//! it, and a purge the copies of a line it erases (SEC-31).

use serde_json::Value;

/// The fields a harness session writes into each of its lines, which a
/// fork rewrites in the lines it repeats: no part of the line's content.
const SESSION_FIELDS: [&str; 2] = ["sessionId", "promptId"];

/// Whether the redacted lines `a` and `b` hold the same content: the
/// same JSON value but for the harness session's own fields, or, when
/// either does not parse, the same text.
#[must_use]
pub fn same_content(a: &str, b: &str) -> bool {
    let parse = |text: &str| -> Option<Value> {
        let mut value: Value = serde_json::from_str(text).ok()?;
        if let Some(fields) = value.as_object_mut() {
            for field in SESSION_FIELDS {
                fields.remove(field);
            }
        }
        Some(value)
    };
    match (parse(a), parse(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests;
