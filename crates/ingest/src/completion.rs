//! Completion events (REC-28, ASM-25): ingest records that a tool call
//! run in the background ended only from a background-end line, the line
//! only the harness writes once such a call ends (Claude Code: a `user`
//! line marked `promptSource` `system` with `origin.kind`
//! `task-notification`). Its content opens with the task id and the
//! call's tool-use id, before any text the model wrote; only those
//! opening fields are read, never the summary after them. No
//! `queue-operation` line, no typed line and no other text ends a call.
//! A background-end line whose opening fields do not read so is format
//! drift (REC-26) and ends nothing. Nothing here reads a file, a clock or
//! randomness.

use serde_json::Value;
use transcript::{Differed, Drift};

/// The longest id an opening field may hold.
const ID_LIMIT: usize = 128;

/// What the opening fields of a background-end line's content are, in
/// order, each an id closed by its tag and a line break.
const OPENING: [(&str, &str); 2] = [
    ("<task-id>", "</task-id>\n"),
    ("<tool-use-id>", "</tool-use-id>\n"),
];

/// Where a background-end line's content opens.
const OPENS: &str = "<task-notification>\n";

/// What a background-end line ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    /// The tool call run in the background whose tool-use id it names.
    Ended(String),
    /// Its opening fields do not read as ASM-25 says: format drift.
    Drift,
}

impl Ending {
    /// What the parsed transcript line `line` ends, when it is a
    /// background-end line; none for any other line.
    #[must_use]
    pub fn of(line: &Value) -> Option<Self> {
        let marked = line["type"] == "user"
            && line["promptSource"] == "system"
            && line["origin"]["kind"] == "task-notification";
        if !marked {
            return None;
        }
        let ended = line["message"]["content"]
            .as_str()
            .and_then(tool_use_id)
            .map_or(Self::Drift, |id| Self::Ended(id.to_owned()));

        Some(ended)
    }
}

/// The tool-use id the opening fields of `content` name, when they read
/// as ASM-25 says.
fn tool_use_id(content: &str) -> Option<&str> {
    let mut rest = content.strip_prefix(OPENS)?;
    let mut ids = OPENING.iter().map(|(open, close)| {
        let field = rest.strip_prefix(open)?;
        let (id, after) = field.split_once(close)?;
        rest = after;
        plain(id).then_some(id)
    });
    let (Some(Some(_task)), Some(Some(call))) = (ids.next(), ids.next()) else {
        return None;
    };

    Some(call)
}

/// Whether `id` is a plain id: not empty, at most [`ID_LIMIT`] bytes of
/// ASCII letters, digits, `.`, `-` and `_`.
fn plain(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= ID_LIMIT
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
}

/// The format drift a background-end line `line` whose opening fields do
/// not read is counted and audited as (REC-26), under the harness
/// version the line names.
#[must_use]
pub fn drift(line: &Value) -> Drift {
    Drift {
        version: line["version"].as_str().map(str::to_owned),
        shape: "background-end".to_owned(),
        differed: Differed::UnrecordedShape,
    }
}

#[cfg(test)]
mod tests;
