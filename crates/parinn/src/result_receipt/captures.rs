//! The check captures of the editing run (ENG-42, LANE-05): each planned
//! command's latest Bash tool call in the run's record, paired by its
//! tool-use id with the tool result that answers it.
//!
//! Only structural fields are read (LANE-05): an event's kind and
//! provenance class, a line's type, a content block's type, a tool
//! call's tool name, id and input command, and a tool result's tool-use
//! id and `is_error`. A tool result's text is never read.

use record::event::{EventKind, Provenance};
use record::id::Address;
use serde_json::Value;
use store::{Store, StoreError, Stored};

/// The tool whose calls run a check.
const BASH: &str = "Bash";

/// One check's capture: the tool call that ran its planned command, and
/// the tool result that answered it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Capture {
    /// The event recording the tool call.
    pub(crate) call: Address,
    /// The event recording its tool result.
    pub(crate) result: Address,
    /// Its tool result's `is_error` is absent or false.
    pub(crate) passed: bool,
}

/// A transcript line of the run: its address, its provenance class and
/// its recorded text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) address: Address,
    pub(crate) provenance: Provenance,
    pub(crate) text: String,
}

/// The transcript lines of the run named `run` (a harness session, and
/// the harness's agent id after a slash for a subagent's run), each of
/// its writers' in the order ingest recorded them, each writer's in seq
/// order; none when the record holds no such run.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub(crate) fn run_lines(store: &Store, run: &str) -> Result<Option<Vec<Line>>, StoreError> {
    let writers: Vec<_> = store
        .ingested_runs()?
        .into_iter()
        .filter(|r| r.run_name() == run)
        .map(|r| r.writer)
        .collect();
    if writers.is_empty() {
        return Ok(None);
    }
    let mut lines = Vec::new();
    for writer in writers {
        lines.extend(store.log(writer)?.iter().filter_map(line));
    }

    Ok(Some(lines))
}

/// The transcript line `event` records, when it records one whole.
fn line(event: &Stored) -> Option<Line> {
    let header = &event.link.header;
    if header.kind != EventKind::TranscriptLine {
        return None;
    }
    let text = event.content.as_ref()?.get("text")?.as_str()?;

    Some(Line {
        address: header.address,
        provenance: header.provenance.clone(),
        text: text.to_owned(),
    })
}

/// The content blocks of a line of `kind`, parsed from `text`.
fn blocks(text: &str, kind: &str) -> Vec<Value> {
    let Ok(Value::Object(mut line)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    if line.get("type").and_then(Value::as_str) != Some(kind) {
        return Vec::new();
    }
    match line
        .remove("message")
        .and_then(|mut m| m.get_mut("content").map(Value::take))
    {
        Some(Value::Array(blocks)) => blocks,
        _ => Vec::new(),
    }
}

/// The Bash tool calls an assistant line makes: each one's tool-use id
/// and input command.
fn calls(text: &str) -> Vec<(String, String)> {
    blocks(text, "assistant")
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
        .filter(|b| b.get("name").and_then(Value::as_str) == Some(BASH))
        .filter_map(|b| {
            let id = b
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())?;
            let command = b.get("input")?.get("command")?.as_str()?;
            Some((id.to_owned(), command.to_owned()))
        })
        .collect()
}

/// The tool results a user line holds: each one's tool-use id, and
/// whether it passed: its `is_error` absent or false.
fn results(text: &str) -> Vec<(String, bool)> {
    blocks(text, "user")
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_result"))
        .filter_map(|b| {
            let id = b.get("tool_use_id").and_then(Value::as_str)?;
            let passed = matches!(b.get("is_error"), None | Some(Value::Bool(false)));
            Some((id.to_owned(), passed))
        })
        .collect()
}

/// The capture of each of `commands`, in order: the latest Bash tool
/// call among `lines` whose input command is the command byte for byte,
/// with the one tool result that answers it. None for a command no call
/// ran, and for a latest call with no recorded result or more than one.
pub(crate) fn captures(lines: &[Line], commands: &[String]) -> Vec<Option<Capture>> {
    let mut called = Vec::new();
    let mut answered = Vec::new();
    for line in lines {
        match &line.provenance {
            Provenance::ToolCall => called.extend(
                calls(&line.text)
                    .into_iter()
                    .map(|(id, command)| (line.address, id, command)),
            ),
            Provenance::ToolResult(tool) if tool == BASH => answered.extend(
                results(&line.text)
                    .into_iter()
                    .map(|(id, passed)| (line.address, id, passed)),
            ),
            _ => {}
        }
    }

    commands
        .iter()
        .map(|command| {
            let (call, id, _) = called.iter().rev().find(|(_, _, c)| c == command)?;
            let mut answers = answered.iter().filter(|(_, a, _)| a == id);
            let (result, _, passed) = answers.next()?;
            answers.next().is_none().then_some(Capture {
                call: *call,
                result: *result,
                passed: *passed,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
