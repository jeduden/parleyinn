//! The events of each check in the runs this node recorded (ENG-42,
//! LANE-05): each Bash tool call of a planned command, paired by its
//! tool-use id with the one tool result in the same writer's log that
//! answers it.
//!
//! It reads only the writers of ingest seats this node's own device key
//! certified, whose origin is `ingested` (PRV-13): a peer's or a
//! bundle's writer is never read, whatever its log holds.
//!
//! It reads only structural fields, the tool result's structural
//! `is_error` among them (LANE-05). It compares a tool call's input
//! command byte for byte with a planned command and never carries it. It
//! never reads a tool result's text.

use std::collections::BTreeMap;

use administration::origin::{self, Origin};
use key::signing::PublicKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, WriterId};
use serde_json::Value;
use store::{Store, StoreError, Stored};

/// The tool whose calls run a check.
const BASH: &str = "Bash";

/// The tool call that ran a check's planned command and the tool result
/// that answered it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CheckEvents {
    /// The event recording the tool call.
    pub(crate) call: Address,
    /// Its tool result's `is_error` is absent or false.
    pub(crate) passed: bool,
}

/// What a transcript line is to a check, by its provenance class alone:
/// a tool call, or the Bash tool's result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Call,
    Result,
}

/// The class a line of `provenance` has to a check; none for every other
/// line, whose text is never read.
fn class(provenance: &Provenance) -> Option<Class> {
    match provenance {
        Provenance::ToolCall => Some(Class::Call),
        Provenance::ToolResult(tool) if tool == BASH => Some(Class::Result),
        _ => None,
    }
}

/// A tool call or Bash tool result line of a writer's log: its address,
/// its class and its recorded text, borrowed from the event that holds
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Line<'a> {
    pub(crate) address: Address,
    pub(crate) class: Class,
    pub(crate) text: &'a str,
}

/// The writers of the runs this node recorded itself, in writer-id
/// order, so what is read of them never depends on the order their logs
/// arrived in (I10): each writer of an ingest seat whose origin, derived
/// from the record and `node_key`, is `ingested` (PRV-13).
///
/// # Errors
///
/// Fails when the store cannot be read.
pub(crate) fn own_run_writers(
    store: &Store,
    node_key: &PublicKey,
) -> Result<Vec<WriterId>, StoreError> {
    Ok(origin::derive(store, node_key)?
        .into_iter()
        .filter(|(_, origin)| *origin == Origin::Ingested)
        .map(|(writer, _)| writer)
        .collect())
}

/// The candidates of each of `commands` in `writer`'s log, as [`find`]
/// gives them. One writer's log is read at a time; only its tool call and
/// Bash tool result lines are parsed, each from the text its event
/// holds, never copied.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub(crate) fn writer_candidates(
    store: &Store,
    writer: WriterId,
    commands: &[String],
) -> Result<Vec<Vec<CheckEvents>>, StoreError> {
    let log = store.log(writer)?;

    Ok(find(log.iter().filter_map(line), commands))
}

/// The tool call or Bash tool result line `event` records, when it
/// records one whole; its class is read before its text is.
fn line(event: &Stored) -> Option<Line<'_>> {
    let header = &event.link.header;
    if header.kind != EventKind::TranscriptLine {
        return None;
    }
    let class = class(&header.provenance)?;
    let text = event.content.as_ref()?.get("text")?.as_str()?;

    Some(Line {
        address: header.address,
        class,
        text,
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

/// The candidates of each of `commands`, in order: each Bash tool call
/// of `lines` whose input command is the command byte for byte, with
/// the one tool result of the same writer that answers it, in the order
/// of `lines`. A call no result answers, or more than one does, is no
/// candidate. Results and commands are each indexed once, so the work
/// grows with `lines` times its logarithm, never with its square
/// (NFR-05).
pub(crate) fn find<'a>(
    lines: impl IntoIterator<Item = Line<'a>>,
    commands: &[String],
) -> Vec<Vec<CheckEvents>> {
    let mut called = Vec::new();
    let mut answers: BTreeMap<(WriterId, String), Vec<bool>> = BTreeMap::new();
    for line in lines {
        match line.class {
            Class::Call => called.extend(
                calls(line.text)
                    .into_iter()
                    .map(|(id, command)| (line.address, id, command)),
            ),
            Class::Result => {
                for (id, passed) in results(line.text) {
                    answers
                        .entry((line.address.writer, id))
                        .or_default()
                        .push(passed);
                }
            }
        }
    }
    // Each planned command ends with its check's name, which the list
    // holds once, so no two of `commands` are the same.
    let index: BTreeMap<&str, usize> = commands
        .iter()
        .enumerate()
        .map(|(i, command)| (command.as_str(), i))
        .collect();

    let mut found = vec![Vec::new(); commands.len()];
    for (call, id, command) in called {
        let (Some(&i), Some(&[passed])) = (
            index.get(command.as_str()),
            answers.get(&(call.writer, id)).map(Vec::as_slice),
        ) else {
            continue;
        };
        found[i].push(CheckEvents { call, passed });
    }

    found
}

#[cfg(test)]
mod tests;
