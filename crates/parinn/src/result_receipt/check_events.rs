//! The events of each check in the runs this node recorded (ENG-42,
//! LANE-05): each Bash tool call of a planned command, paired by its
//! tool-use id with the one tool result in the same writer's log that
//! answers it; and every tool call of each run, any tool's, with when it
//! ran, so a planned check's result is bound to a tree only when no
//! other call ran beside it (REC-27).
//!
//! It reads only the writers of the run seats and ingest seats this
//! node's own keys certified, whose origin is `witnessed` or `ingested`
//! (PRV-13), never a device seat's: a peer's or a bundle's writer is
//! never read, whatever its log holds.
//!
//! It reads only structural fields, the tool result's structural
//! `is_error` among them (LANE-05), and each line's place in its
//! writer's log. It compares a tool call's input command byte for byte
//! with a planned command and never carries it. It never reads a tool
//! result's text. A `harness_text` or `unparsed` line is read only for
//! the tool calls it seems to make, each counted as one that names none
//! and runs on. A
//! line of no class here is skipped before its content is loaded, so
//! what is held grows with a writer's tool calls, never with its whole
//! log.

use std::collections::BTreeMap;

use administration::origin::{KeySet, Origin, is_device_seat};
use key::signing::PublicKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, Seq, WriterId};
use serde_json::Value;
use store::{Store, StoreError, Stored};

/// The tool whose calls run a check.
const BASH: &str = "Bash";

/// The tool call that ran a check's planned command and the tool result
/// that answered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckEvents {
    /// The event recording the tool call.
    pub(crate) call: Address,
    /// Its tool result's `is_error` is absent or false.
    pub(crate) passed: bool,
    /// The call while it ran, its tool-use id with it.
    pub(crate) ran: CallInterval,
}

/// A recorded tool call, any tool's, from the line that made it to the
/// line of the tool result that answered it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CallInterval {
    pub(crate) tool_use_id: String,
    /// The seq of its line in its writer's log.
    pub(crate) called: Seq,
    /// The seq of the tool result line that answered it: none while no
    /// tool result answers it; the latest one when more than one does.
    pub(crate) answered: Option<Seq>,
    /// Its input asks it to run in the background, so its tool result
    /// says nothing of when it ends.
    pub(crate) background: bool,
}

/// What capture recorded of one writer's tool calls: the candidates of
/// each planned command, and every tool call with when it ran.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WriterCalls {
    pub(crate) candidates: Vec<Vec<CheckEvents>>,
    pub(crate) calls: Vec<CallInterval>,
}

/// What a transcript line is to a check, by its provenance class alone:
/// a tool call, a line that may hold a tool's result, or a line never
/// classified by its fields: a `harness_text` line, which may be one kept
/// whole as format drift, or an `unparsed` one (REC-05, REC-26).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Call,
    Result,
    Unclassified,
}

/// The class a line of `provenance` has to a check; none for every other
/// line, whose text is never read. A tool result takes its tool's class
/// (PRV-01). A line never classified by its fields (REC-26) answers no
/// call, and each tool call it seems to make, whatever its line's type,
/// counts as one that names no tool call and runs on, so what it holds
/// can only leave a result unbound.
fn class(provenance: &Provenance) -> Option<Class> {
    match provenance {
        Provenance::ToolCall => Some(Class::Call),
        Provenance::ToolResult(_)
        | Provenance::Mcp(_)
        | Provenance::Web
        | Provenance::File
        | Provenance::SubagentResult => Some(Class::Result),
        Provenance::HarnessText | Provenance::Unparsed => Some(Class::Unclassified),
        _ => None,
    }
}

/// Whether `kind` records a transcript line, parsed or not.
fn recorded_line(kind: EventKind) -> bool {
    matches!(kind, EventKind::TranscriptLine | EventKind::UnparsedLine)
}

/// A tool call or tool result line of a writer's log: its address, its
/// class and its recorded text, borrowed from the event that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Line<'a> {
    pub(crate) address: Address,
    pub(crate) class: Class,
    pub(crate) text: &'a str,
}

/// The writers of the runs this node recorded itself, in writer-id
/// order, so what is read of them never depends on the order their logs
/// arrived in (I10): each writer of a run seat whose origin, derived
/// from the record and `node_key`, is `witnessed`, as live ingest
/// appends it, or of an ingest seat whose origin is `ingested`, as
/// `parinn ingest` appends it (PRV-13, REC-19); never a device seat's.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub(crate) fn own_run_writers(
    store: &Store,
    node_key: &PublicKey,
) -> Result<Vec<WriterId>, StoreError> {
    let keys = KeySet::load(store, node_key)?;
    let mut writers: Vec<WriterId> = store
        .seats()?
        .iter()
        .filter(|seat| {
            !is_device_seat(seat)
                && matches!(keys.origin_of(seat), Origin::Witnessed | Origin::Ingested)
        })
        .map(|seat| seat.writer)
        .collect();
    writers.sort_unstable();

    Ok(writers)
}

/// The tool calls of `writer`'s log, and the candidates of each of
/// `commands` among them, as [`Scan`] reads them. Only its tool call
/// and tool result lines are loaded, one at a time, each parsed from
/// the text its event holds; no other line's content is read.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub(crate) fn writer_calls(
    store: &Store,
    writer: WriterId,
    commands: &[String],
) -> Result<WriterCalls, StoreError> {
    let mut scan = Scan::new(commands);
    store.visit_log(
        writer,
        &|kind, provenance| recorded_line(kind) && class(provenance).is_some(),
        &mut |event| {
            if let Some(line) = line(&event) {
                scan.add(line);
            }
        },
    )?;

    Ok(scan.finish())
}

/// The line of a class here that `event` records; its class is read
/// before its text is. Its text is empty when its content does not
/// read, so a tool call line whose text is gone counts as a call that
/// names no tool call and runs on.
fn line(event: &Stored) -> Option<Line<'_>> {
    let header = &event.link.header;
    if !recorded_line(header.kind) {
        return None;
    }
    let class = class(&header.provenance)?;
    let text = event
        .content
        .as_ref()
        .and_then(|c| c.get("text"))
        .and_then(Value::as_str)
        .unwrap_or_default();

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

/// A tool call an assistant line makes: its tool-use id, which of the
/// planned commands it runs, when it is a Bash call of one byte for
/// byte, and whether it runs in the background.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Called {
    id: String,
    planned: Option<usize>,
    background: bool,
}

impl Called {
    /// A tool call whose line or block does not read: it names no tool
    /// call and runs on, so it may stand beside any check after it.
    fn unknown() -> Self {
        Self {
            id: String::new(),
            planned: None,
            background: true,
        }
    }
}

/// The tool calls an assistant line makes, any tool's, the planned
/// commands named by their place in `index`; a block with no tool-use id
/// is an unknown call. A `run_in_background` that is neither absent nor
/// `false` counts as in the background, so what cannot be decided never
/// binds.
fn calls(text: &str, index: &BTreeMap<&str, usize>) -> Vec<Called> {
    blocks(text, "assistant")
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
        .map(|b| {
            let Some(id) = b
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
            else {
                return Called::unknown();
            };
            let input = b.get("input");
            let bash = b.get("name").and_then(Value::as_str) == Some(BASH);
            let planned = input
                .and_then(|i| i.get("command"))
                .and_then(Value::as_str)
                .filter(|_| bash)
                .and_then(|command| index.get(command).copied());
            let background = !matches!(
                input.and_then(|i| i.get("run_in_background")),
                None | Some(Value::Bool(false))
            );

            Called {
                id: id.to_owned(),
                planned,
                background,
            }
        })
        .collect()
}

/// How many tool calls a line never classified by its fields seems to
/// make: the `tool_use` blocks of its message's content, whatever its
/// line's type, or one when its text is no JSON, as for a tool call line
/// that cannot be read. Nothing else of it is read, its tool-use ids
/// included.
fn seeming_calls(text: &str) -> usize {
    let Ok(line) = serde_json::from_str::<Value>(text) else {
        return 1;
    };
    line.get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array)
        .map_or(0, |blocks| {
            blocks
                .iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
                .count()
        })
}

/// The tool results a user line holds: each one's tool-use id, and
/// whether it passed: its `is_error` absent or false.
fn results(text: &str) -> Vec<(String, bool)> {
    blocks(text, "user")
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_result"))
        .filter_map(|b| {
            let id = b
                .get("tool_use_id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())?;
            let passed = matches!(b.get("is_error"), None | Some(Value::Bool(false)));
            Some((id.to_owned(), passed))
        })
        .collect()
}

/// A writer's tool calls and tool results as its lines are read, in
/// order. Each planned command ends with its check's name, which the
/// list holds once, so no two commands are the same.
struct Scan<'c> {
    index: BTreeMap<&'c str, usize>,
    commands: usize,
    called: Vec<(Address, Called)>,
    /// Each tool result's seq and whether it passed, by its writer and
    /// tool-use id: only one in the same writer's log answers a call.
    answers: BTreeMap<(WriterId, String), Vec<(Seq, bool)>>,
}

impl<'c> Scan<'c> {
    fn new(commands: &'c [String]) -> Self {
        Self {
            index: commands
                .iter()
                .enumerate()
                .map(|(i, command)| (command.as_str(), i))
                .collect(),
            commands: commands.len(),
            called: Vec::new(),
            answers: BTreeMap::new(),
        }
    }

    fn add(&mut self, line: Line<'_>) {
        match line.class {
            Class::Call => {
                let mut found = calls(line.text, &self.index);
                if found.is_empty() {
                    found.push(Called::unknown());
                }
                self.called
                    .extend(found.into_iter().map(|c| (line.address, c)));
            }
            Class::Unclassified => {
                let seemed = seeming_calls(line.text);
                self.called
                    .extend((0..seemed).map(|_| (line.address, Called::unknown())));
            }
            Class::Result => {
                for (id, passed) in results(line.text) {
                    self.answers
                        .entry((line.address.writer, id))
                        .or_default()
                        .push((line.address.seq, passed));
                }
            }
        }
    }

    /// Each call with when it ran, and each planned command's
    /// candidates: its calls the one tool result answers, in the order
    /// read. Results are indexed once, so the work grows with the lines
    /// times its logarithm, never with its square.
    fn finish(self) -> WriterCalls {
        let mut found = WriterCalls {
            candidates: vec![Vec::new(); self.commands],
            calls: Vec::with_capacity(self.called.len()),
        };
        for (call, c) in self.called {
            let answers = self
                .answers
                .get(&(call.writer, c.id.clone()))
                .map_or(&[][..], Vec::as_slice);
            let ran = CallInterval {
                tool_use_id: c.id,
                called: call.seq,
                answered: answers.iter().map(|(seq, _)| *seq).max(),
                background: c.background,
            };
            if let (Some(i), [(_, passed)]) = (c.planned, answers) {
                found.candidates[i].push(CheckEvents {
                    call,
                    passed: *passed,
                    ran: ran.clone(),
                });
            }
            found.calls.push(ran);
        }

        found
    }
}

#[cfg(test)]
mod tests;
