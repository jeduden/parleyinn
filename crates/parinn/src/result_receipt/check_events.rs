//! The events of each check in the runs this node recorded (ENG-42,
//! LANE-05): each Bash tool call of a planned command, paired by its
//! tool-use id with the one tool result in the same writer's log that
//! answers it; and every tool call of each run, any tool's, with when it
//! ran, so a planned check's result is bound to a tree only when no
//! other call ran beside it (REC-27).
//!
//! It reads only the writers of ingest seats this node's own device key
//! certified, whose origin is `ingested` (PRV-13): a peer's or a
//! bundle's writer is never read, whatever its log holds.
//!
//! It reads only structural fields, the tool result's structural
//! `is_error` among them (LANE-05), and each line's transcript
//! timestamp, kept beside its header (REC-12). It compares a tool call's
//! input command byte for byte with a planned command and never carries
//! it. It never reads a tool result's text. A line of no class here is
//! skipped before its content is loaded, so what is held grows with a
//! writer's tool calls, never with its whole log.

use std::collections::BTreeMap;

use administration::origin::{self, Origin};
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
    pub(crate) called: LinePlace,
    /// None while no tool result answers it; the latest one when more
    /// than one does.
    pub(crate) answered: Option<LinePlace>,
    /// Its input asks it to run in the background, so its tool result
    /// says nothing of when it ends.
    pub(crate) background: bool,
}

/// Where a line sits in the record: its seq in its writer's log, and its
/// transcript timestamp, when that reads as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LinePlace {
    pub(crate) seq: Seq,
    pub(crate) transcript_timestamp: Option<TranscriptTimestamp>,
}

/// A transcript timestamp in RFC 3339's UTC form, to the nanosecond:
/// `YYYY-MM-DDTHH:MM:SS[.fraction]Z`. Its order is the time's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TranscriptTimestamp {
    /// Its date and time to the second, as fourteen digits.
    seconds: [u8; 14],
    nanos: u32,
}

/// The shape of a transcript timestamp's first 19 bytes: `d` is a digit.
const SHAPE: &[u8; 19] = b"dddd-dd-ddTdd:dd:dd";

impl TranscriptTimestamp {
    /// The transcript timestamp `text` spells, none when it is not in
    /// the one UTC form.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        let (head, rest) = bytes.split_at_checked(SHAPE.len())?;
        let mut seconds = [0; 14];
        let mut digits = 0;
        for (byte, shape) in head.iter().zip(SHAPE) {
            match shape {
                b'd' if byte.is_ascii_digit() => {
                    seconds[digits] = *byte;
                    digits += 1;
                }
                b'd' => return None,
                _ if byte != shape => return None,
                _ => {}
            }
        }
        let fraction = match rest {
            [b'Z'] => &[][..],
            [b'.', fraction @ .., b'Z'] if (1..=9).contains(&fraction.len()) => fraction,
            _ => return None,
        };
        if !fraction.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let nanos = fraction
            .iter()
            .chain(std::iter::repeat(&b'0'))
            .take(9)
            .fold(0, |n, d| n * 10 + u32::from(d - b'0'));

        Some(Self { seconds, nanos })
    }
}

/// What capture recorded of one writer's tool calls: the candidates of
/// each planned command, and every tool call with when it ran.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WriterCalls {
    pub(crate) candidates: Vec<Vec<CheckEvents>>,
    pub(crate) calls: Vec<CallInterval>,
}

/// What a transcript line is to a check, by its provenance class alone:
/// a tool call, or a line that may hold a tool's result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Call,
    Result,
}

/// The class a line of `provenance` has to a check; none for every other
/// line, whose text is never read. A tool result takes its tool's class
/// (PRV-01). A `harness_text` line is never classified by its fields
/// (REC-26), so a call it alone answers runs on.
fn class(provenance: &Provenance) -> Option<Class> {
    match provenance {
        Provenance::ToolCall => Some(Class::Call),
        Provenance::ToolResult(_)
        | Provenance::Mcp(_)
        | Provenance::Web
        | Provenance::File
        | Provenance::SubagentResult => Some(Class::Result),
        _ => None,
    }
}

/// A tool call or tool result line of a writer's log: its address, its
/// transcript timestamp, its class and its recorded text, borrowed from
/// the event that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Line<'a> {
    pub(crate) address: Address,
    pub(crate) transcript_timestamp: Option<TranscriptTimestamp>,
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
        &|kind, provenance| kind == EventKind::TranscriptLine && class(provenance).is_some(),
        &mut |event| {
            if let Some(line) = line(&event) {
                scan.add(line);
            }
        },
    )?;

    Ok(scan.finish())
}

/// The tool call or tool result line `event` records, when it records
/// one whole; its class is read before its text is.
fn line(event: &Stored) -> Option<Line<'_>> {
    let header = &event.link.header;
    if header.kind != EventKind::TranscriptLine {
        return None;
    }
    let class = class(&header.provenance)?;
    let text = event.content.as_ref()?.get("text")?.as_str()?;

    Some(Line {
        address: header.address,
        transcript_timestamp: event
            .transcript_timestamp
            .as_deref()
            .and_then(TranscriptTimestamp::parse),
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
    called: Vec<(Address, Option<TranscriptTimestamp>, Called)>,
    /// Each tool result by its writer and tool-use id: only one in the
    /// same writer's log answers a call.
    answers: BTreeMap<(WriterId, String), Vec<(LinePlace, bool)>>,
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
                self.called.extend(
                    found
                        .into_iter()
                        .map(|c| (line.address, line.transcript_timestamp, c)),
                );
            }
            Class::Result => {
                let place = LinePlace {
                    seq: line.address.seq,
                    transcript_timestamp: line.transcript_timestamp,
                };
                for (id, passed) in results(line.text) {
                    self.answers
                        .entry((line.address.writer, id))
                        .or_default()
                        .push((place, passed));
                }
            }
        }
    }

    /// Each call with when it ran, and each planned command's
    /// candidates: its calls the one tool result answers, in the order
    /// read. Results are indexed once, so the work grows with the lines
    /// times its logarithm, never with its square (NFR-05).
    fn finish(self) -> WriterCalls {
        let mut found = WriterCalls {
            candidates: vec![Vec::new(); self.commands],
            calls: Vec::with_capacity(self.called.len()),
        };
        for (call, transcript_timestamp, c) in self.called {
            let answers = self
                .answers
                .get(&(call.writer, c.id.clone()))
                .map_or(&[][..], Vec::as_slice);
            let ran = CallInterval {
                tool_use_id: c.id,
                called: LinePlace {
                    seq: call.seq,
                    transcript_timestamp,
                },
                answered: answers.iter().map(|(m, _)| *m).max_by_key(|m| m.seq),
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
