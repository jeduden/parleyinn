//! The events of each check in the runs this node recorded (ENG-42,
//! LANE-05): each Bash tool call of a planned command, paired by its
//! tool-use id with the one tool result in the same writer's log that
//! answers it; and every tool call of each run, any tool's, with when it
//! ran, so a planned check's result is bound to a tree only when no
//! other call ran beside it (REC-27).
//!
//! It reads only the writers of the run seats and ingest seats this
//! node's device key certified, or a key a node identity change
//! replaced, never a device seat's: a peer's or a bundle's writer is
//! never read, whatever its log holds.
//!
//! It reads only structural fields, the tool result's structural
//! `is_error` among them (LANE-05), each line's harness session and
//! agent id, the agent id and `isAsync` of an `Agent` tool call's tool
//! result, the `resumedAgentId` and `revivedAgentId` of any tool result
//! (REC-02), and each line's place in its writer's log. It compares a tool call's input command byte for byte
//! with a planned command and never carries it. It never reads a tool
//! result's text. A `harness_text` or `unparsed` line is read only for
//! the tool calls it seems to make, each counted as one that names none
//! and runs on; a bookkeeping line, one that matches exactly the shape of a
//! harness bookkeeping line type, makes none, whatever copy of a tool
//! call it holds (REC-29). A
//! line of no class here is skipped before its content is loaded, so
//! what is held grows with a writer's tool calls, never with its whole
//! log.

use std::collections::{BTreeMap, BTreeSet};

use administration::origin::{DeviceKeys, is_device_seat};
use ingest::Bookkeeping;
use key::signing::PublicKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, Seq, WriterId};
use serde_json::Value;
use store::{Store, StoreError, Stored};

use super::between::RunId;

/// The tool whose calls run a check.
const BASH: &str = "Bash";

/// The tool whose calls start a subagent's run (REC-02).
const AGENT: &str = "Agent";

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
/// each planned command, every tool call with when it ran, the run its
/// lines name and the agent ids its `Agent` tool results claim.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WriterCalls {
    pub(crate) candidates: Vec<Vec<CheckEvents>>,
    pub(crate) calls: Vec<CallInterval>,
    /// The run every tool call and tool result line of the writer names
    /// by its harness session and agent id; none when one names none, or
    /// two name different runs, so it is never guessed.
    pub(crate) run: Option<RunId>,
    /// Each agent id a tool result of an `Agent` tool call names
    /// (REC-02), with that call's tool-use id, in the order read: only
    /// from a line holding that one tool result.
    pub(crate) claims: Vec<(String, String)>,
    /// Each agent id a tool result names by `resumedAgentId` or
    /// `revivedAgentId`, any tool's, from any tool result line, whether or
    /// not its tool result names a call:
    /// a subagent's run the harness continued (REC-02).
    pub(crate) continued: BTreeSet<String>,
    /// How many `resumedAgentId` or `revivedAgentId` fields were present
    /// but no plain agent id (I6).
    pub(crate) unread_continued: usize,
    /// How many tool call and tool result lines were no JSON object:
    /// each call counts as one that names none and runs on, and each
    /// result answers nothing, so they can only leave a result unbound
    /// or a gap (I6).
    pub(crate) unread: usize,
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
/// can only leave a result unbound; but for a bookkeeping line, which
/// [`Scan`] tells by its recorded shape and reads for nothing.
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

/// The writers of the runs this node recorded or ingested, each list in
/// writer-id order, so what is read of them never depends on the order
/// their logs arrived in (I10).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RunWriters {
    /// Those of the node's device key: they hold a check's candidates.
    pub(crate) own: Vec<WriterId>,
    /// Those of a device key a node identity change replaced: their
    /// calls can only block a check, never answer one (REC-29).
    pub(crate) replaced_key: Vec<WriterId>,
}

/// The writers of each run seat and ingest seat this node
/// keys certified for the node whose device key is `node_key`, as live
/// ingest and `parinn ingest` append them (PRV-13, REC-19, REC-24);
/// never a device seat's, a peer's or a bundle's. After a node identity
/// change the new key's writers read origin `peer` until a confirm, yet
/// hold what this node recorded (ENG-42). A replaced key's writers are
/// kept apart: their calls block a check and answer none.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub(crate) fn run_writers(store: &Store, node_key: &PublicKey) -> Result<RunWriters, StoreError> {
    let keys = DeviceKeys::load(store, node_key)?;
    let mut found = RunWriters::default();
    for seat in store.seats()? {
        if is_device_seat(&seat) {
            continue;
        }
        if keys.certified(&seat) {
            found.own.push(seat.writer);
        } else if keys.certified_by_replaced_key(&seat) {
            found.replaced_key.push(seat.writer);
        }
    }
    found.own.sort_unstable();
    found.replaced_key.sort_unstable();

    Ok(found)
}

/// The tool calls of `writer`'s log, and the candidates of each of
/// `commands` among them, as [`Scan`] reads them. Only its tool call
/// and tool result lines are loaded, one at a time, each parsed from
/// the text its event holds; no other line's content is read, and a
/// line `bookkeeping` tells as the harness's bookkeeping makes no call.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub(crate) fn writer_calls(
    store: &Store,
    writer: WriterId,
    commands: &[String],
    bookkeeping: &Bookkeeping,
) -> Result<WriterCalls, StoreError> {
    let mut scan = Scan::new(commands, bookkeeping);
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

/// A line's text parsed, or `null` when it is no JSON.
fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

/// The content blocks of `line` when it is a line of `kind`.
fn blocks<'v>(line: &'v Value, kind: &str) -> &'v [Value] {
    if line.get("type").and_then(Value::as_str) != Some(kind) {
        return &[];
    }
    line.get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The run `line` names: its `sessionId`, and its `agentId` when it
/// carries one; none when either does not read as a plain id.
fn named_run(line: &Value) -> Option<RunId> {
    let id = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    let session = line.get("sessionId").and_then(id)?;
    let agent = match line.get("agentId") {
        None => None,
        Some(v) => Some(id(v)?),
    };

    Some((session, agent))
}

/// The tool-use ids of the `Agent` tool calls an assistant line makes.
fn agent_calls(line: &Value) -> impl Iterator<Item = &str> {
    blocks(line, "assistant")
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
        .filter(|b| b.get("name").and_then(Value::as_str) == Some(AGENT))
        .filter_map(|b| b.get("id").and_then(Value::as_str))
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
fn calls_of(line: &Value, index: &BTreeMap<&str, usize>) -> Vec<Called> {
    blocks(line, "assistant")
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
/// included. [`Scan`] never asks it of a bookkeeping line.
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
fn results_of(line: &Value) -> Vec<(String, bool)> {
    blocks(line, "user")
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

/// The agent ids the `toolUseResult` of the tool result line `line`
/// names by `resumedAgentId` or `revivedAgentId`: each names a subagent's
/// run the harness continued, in the background, whatever tool's result
/// it is (REC-02, ASM-24). Beside them, how many such fields are present
/// but no plain agent id, so a changed form is counted, never read as no
/// continuation without a trace (I6).
fn continued(line: &Value) -> (Vec<String>, usize) {
    let Some(result) = line.get("toolUseResult").filter(|r| r.is_object()) else {
        return (Vec::new(), 0);
    };
    let mut ids = Vec::new();
    let mut unread = 0;
    for key in ["resumedAgentId", "revivedAgentId"] {
        match result.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::String(id)) if !id.is_empty() => ids.push(id.clone()),
            Some(_) => unread += 1,
        }
    }
    (ids, unread)
}

/// A writer's tool calls and tool results as its lines are read, in
/// order. Each planned command ends with its check's name, which the
/// list holds once, so no two commands are the same.
struct Scan<'c> {
    /// Tells the harness's bookkeeping lines, which make no call.
    bookkeeping: &'c Bookkeeping,
    index: BTreeMap<&'c str, usize>,
    commands: usize,
    called: Vec<(Address, Called)>,
    /// Each tool result's seq and whether it passed, by its writer and
    /// tool-use id: only one in the same writer's log answers a call.
    answers: BTreeMap<(WriterId, String), Vec<(Seq, bool)>>,
    /// The run each tool call and tool result line names.
    runs: BTreeSet<Option<RunId>>,
    /// The tool-use ids of its `Agent` tool calls.
    agents: BTreeSet<String>,
    /// Each agent id a tool result's `toolUseResult` names, with the
    /// tool-use id of the one tool result its line holds.
    claims: Vec<(String, String)>,
    /// Each agent id a tool result names by `resumedAgentId` or
    /// `revivedAgentId`.
    continued: BTreeSet<String>,
    /// How many continuing agent ids did not read.
    unread_continued: usize,
    /// The tool-use ids of the calls a tool result says the harness ran
    /// in the background.
    asynchronous: BTreeSet<String>,
    /// How many tool call and tool result lines were no JSON object.
    unread: usize,
}

impl<'c> Scan<'c> {
    fn new(commands: &'c [String], bookkeeping: &'c Bookkeeping) -> Self {
        Self {
            bookkeeping,
            index: commands
                .iter()
                .enumerate()
                .map(|(i, command)| (command.as_str(), i))
                .collect(),
            commands: commands.len(),
            called: Vec::new(),
            answers: BTreeMap::new(),
            runs: BTreeSet::new(),
            agents: BTreeSet::new(),
            claims: Vec::new(),
            continued: BTreeSet::new(),
            unread_continued: 0,
            asynchronous: BTreeSet::new(),
            unread: 0,
        }
    }

    fn add(&mut self, line: Line<'_>) {
        match line.class {
            Class::Call => {
                let parsed = parsed(line.text);
                self.unread += usize::from(!parsed.is_object());
                self.runs.insert(named_run(&parsed));
                self.agents.extend(agent_calls(&parsed).map(str::to_owned));
                let mut found = calls_of(&parsed, &self.index);
                if found.is_empty() {
                    found.push(Called::unknown());
                }
                self.called
                    .extend(found.into_iter().map(|c| (line.address, c)));
            }
            Class::Unclassified => {
                if self.bookkeeping.is_line(line.text) {
                    return;
                }
                let seemed = seeming_calls(line.text);
                self.called
                    .extend((0..seemed).map(|_| (line.address, Called::unknown())));
            }
            Class::Result => {
                let parsed = parsed(line.text);
                self.unread += usize::from(!parsed.is_object());
                self.runs.insert(named_run(&parsed));
                let (ids, unread) = continued(&parsed);
                self.continued.extend(ids);
                self.unread_continued += unread;
                let answered = results_of(&parsed);
                if let [(id, _)] = answered.as_slice() {
                    self.agent_result(&parsed, id);
                }
                for (id, passed) in answered {
                    self.answers
                        .entry((line.address.writer, id))
                        .or_default()
                        .push((line.address.seq, passed));
                }
            }
        }
    }

    /// What the `toolUseResult` of the line `parsed`, holding the one
    /// tool result of the call `id`, says of it: the agent id it names,
    /// and whether the harness ran the call in the background, its
    /// `isAsync` neither absent nor `false`.
    fn agent_result(&mut self, parsed: &Value, id: &str) {
        let Some(result) = parsed.get("toolUseResult").filter(|r| r.is_object()) else {
            return;
        };
        if let Some(agent) = result
            .get("agentId")
            .and_then(Value::as_str)
            .filter(|a| !a.is_empty())
        {
            self.claims.push((agent.to_owned(), id.to_owned()));
        }
        if !matches!(result.get("isAsync"), None | Some(Value::Bool(false))) {
            self.asynchronous.insert(id.to_owned());
        }
    }

    /// Each call with when it ran, and each planned command's
    /// candidates: its calls the one tool result answers, in the order
    /// read. Results are indexed once, so the work grows with the lines
    /// times its logarithm, never with its square.
    fn finish(self) -> WriterCalls {
        let mut runs = self.runs.into_iter();
        let mut found = WriterCalls {
            candidates: vec![Vec::new(); self.commands],
            calls: Vec::with_capacity(self.called.len()),
            run: match (runs.next(), runs.next()) {
                (Some(run), None) => run,
                _ => None,
            },
            claims: self
                .claims
                .into_iter()
                .filter(|(_, id)| self.agents.contains(id))
                .collect(),
            continued: self.continued,
            unread_continued: self.unread_continued,
            unread: self.unread,
        };
        for (call, c) in self.called {
            let answers = self
                .answers
                .get(&(call.writer, c.id.clone()))
                .map_or(&[][..], Vec::as_slice);
            let background = c.background || self.asynchronous.contains(&c.id);
            let ran = CallInterval {
                tool_use_id: c.id,
                called: call.seq,
                answered: answers.iter().map(|(seq, _)| *seq).max(),
                background,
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
