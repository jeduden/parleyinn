//! What a recorded event says of its run's spans and end (LMK-01): the
//! structural marks of its transcript line, or of its hook observation.
//! It reads the line's structural fields alone, never to carry its text
//! anywhere. Nothing here reads a file, a clock or randomness.

use administration::quarantine::utc_seconds;
use record::event::{EventKind, Provenance};
use serde_json::{Map, Value};

use crate::completion::Ending;
use crate::run::RunKey;

/// The tool whose calls start a subagent's run (REC-02).
const SUBAGENT_TOOL: &str = "Agent";

/// The tool whose calls continue a subagent's run.
const MESSAGE_TOOL: &str = "SendMessage";

/// An instant: whole seconds since the Unix epoch, and nanoseconds past
/// them.
pub type Instant = (i64, u32);

/// The instant `stamp` names, its offset applied; none for one that is no
/// well-formed transcript timestamp.
#[must_use]
pub fn instant(stamp: &str) -> Option<Instant> {
    if !crate::well_formed(stamp) {
        return None;
    }
    let fraction = stamp.get(19..).and_then(|rest| rest.strip_prefix('.'));
    let nanos = fraction.map_or(0, |f| {
        let digits = f.bytes().take_while(u8::is_ascii_digit).chain([b'0'; 9]);
        digits.take(9).fold(0, |n, d| n * 10 + u32::from(d - b'0'))
    });

    Some((utc_seconds(stamp)?, nanos))
}

/// The input that starts a turn, as far as the record shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// Text typed at the harness's own input, the record classifying it
    /// `user`.
    User,
    /// Input the line marks as typed, which the record does not classify
    /// `user`: who supplied it is not shown.
    Typed,
    /// A subagent's delegated task: a run's tool call supplied it, which
    /// its line does not show. It is never the user's, whatever its
    /// class (PRV-15).
    Delegated,
    /// Input the line shows a run's tool call supplied (PRV-15).
    Tool,
}

/// What a tool result says of the call it answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The report of a subagent run in the foreground, by its agent id.
    Report { call: String, agent: String },
    /// A subagent's run started in the background, or continued.
    Started {
        call: String,
        agent: String,
        continued: bool,
    },
    /// Another call run in the background.
    Background { call: String },
}

/// A start or end observation of a harness session (REC-28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub harness_session: String,
    /// Whether it is a start observation, else an end observation.
    pub start: bool,
    /// Its hook order; none where it keeps none that reads.
    pub hook_order: Option<u64>,
}

impl Observation {
    /// What the hook observation holding `content` says, when it is a
    /// start or end observation that names its harness session.
    fn of(content: &Value) -> Option<Self> {
        let start = match content["hook"].as_str()? {
            "SessionStart" => true,
            "SessionEnd" => false,
            _ => return None,
        };
        let harness_session = content["harness_session"]
            .as_str()
            .filter(|s| !s.is_empty())?;

        Some(Self {
            harness_session: harness_session.to_owned(),
            start,
            hook_order: content["hook_order"].as_u64(),
        })
    }
}

/// What one event says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    /// The line number of a transcript line's event.
    pub line: Option<u64>,
    /// The run a transcript line names.
    pub run: Option<RunKey>,
    /// The instant the line's timestamp names.
    pub at: Option<Instant>,
    pub turn: Option<Turn>,
    /// Whether a `user` or `assistant` line is a turn end; none for any
    /// other line.
    pub turn_end: Option<bool>,
    pub compaction: bool,
    /// The tool-use ids of the calls that start a subagent.
    pub subagent_calls: Vec<String>,
    /// The tool-use ids of the calls that may continue one.
    pub message_calls: Vec<String>,
    pub answer: Option<Answer>,
    /// The call a background-end line ends.
    pub ended_call: Option<String>,
    pub harness_session_observed: Option<Observation>,
}

impl Marks {
    /// What the event of `kind` holding `content` says; nothing when a
    /// purge erased its content or its line is no JSON object.
    #[must_use]
    pub fn of(kind: EventKind, content: Option<&Value>) -> Self {
        let Some(content) = content else {
            return Self::default();
        };
        match kind {
            EventKind::HookObservation => Self {
                harness_session_observed: Observation::of(content),
                ..Self::default()
            },
            EventKind::TranscriptLine => Self::line(content),
            EventKind::UnparsedLine | EventKind::RepeatReference => Self {
                line: content["line"].as_u64(),
                ..Self::default()
            },
            _ => Self::default(),
        }
    }

    /// These marks of the event the record classifies as `provenance`:
    /// only that classification makes a typed line's turn the user's, the
    /// line's own marks never (LMK-01, PRV-15).
    #[must_use]
    pub fn under(mut self, provenance: &Provenance) -> Self {
        if self.turn == Some(Turn::Typed) && *provenance == Provenance::User {
            self.turn = Some(Turn::User);
        }

        self
    }

    fn line(content: &Value) -> Self {
        let mut marks = Self {
            line: content["line"].as_u64(),
            ..Self::default()
        };
        let parsed = content["text"]
            .as_str()
            .and_then(|t| serde_json::from_str::<Value>(t).ok())
            .unwrap_or_default();
        let Some(line) = parsed.as_object() else {
            return marks;
        };
        let text = |key: &str| line.get(key).and_then(Value::as_str);
        marks.run = text("sessionId")
            .filter(|s| !s.is_empty())
            .map(|harness_session| RunKey {
                agent_id: text("agentId").filter(|s| !s.is_empty()).map(str::to_owned),
                harness_session: harness_session.to_owned(),
            });
        marks.at = text("timestamp").and_then(instant);
        let blocks = blocks(line);
        match text("type") {
            Some("system") => marks.compaction = text("subtype") == Some("compact_boundary"),
            Some("assistant") => {
                marks.turn_end = Some(crate::turn_end(&parsed));
                marks.calls(blocks);
            }
            Some("user") => {
                marks.turn_end = Some(false);
                marks.turn = turn(line, blocks);
                marks.answer = answer(line, blocks);
                marks.ended_call = match Ending::of(&parsed) {
                    Some(Ending::Ended(call)) => Some(call),
                    _ => None,
                };
            }
            _ => {}
        }

        marks
    }

    fn calls(&mut self, blocks: &[Value]) {
        for block in blocks.iter().filter(|b| b["type"] == "tool_use") {
            let (Some(id), Some(name)) = (block["id"].as_str(), block["name"].as_str()) else {
                continue;
            };
            if name == SUBAGENT_TOOL {
                self.subagent_calls.push(id.to_owned());
            } else if name == MESSAGE_TOOL {
                self.message_calls.push(id.to_owned());
            }
        }
    }
}

/// The content blocks of `line`'s message.
fn blocks(line: &Map<String, Value>) -> &[Value] {
    line.get("message")
        .and_then(|m| m["content"].as_array())
        .map_or(&[], Vec::as_slice)
}

/// The turn a `user` line starts: a message a tool call sent a
/// subagent, a subagent's delegated task, or typed input.
fn turn(line: &Map<String, Value>, blocks: &[Value]) -> Option<Turn> {
    if line
        .get("origin")
        .is_some_and(|o| o["kind"] == "coordinator")
    {
        return Some(Turn::Tool);
    }
    if blocks.iter().any(|b| b["type"] == "tool_result") {
        return None;
    }
    if delegated(line) {
        return Some(Turn::Delegated);
    }
    let content = line.get("message").map(|m| &m["content"]);
    let texts: Vec<&str> = match content.and_then(Value::as_str) {
        Some(text) => vec![text],
        None => blocks.iter().filter_map(|b| b["text"].as_str()).collect(),
    };

    provenance::marked_typed(line, &texts).then_some(Turn::Typed)
}

/// Whether the `user` line `line` is a subagent's delegated task: the one
/// its transcript begins with, so the one that says it has no parent. A
/// compaction summary and a coordinator's message each name theirs.
fn delegated(line: &Map<String, Value>) -> bool {
    let agent = line.get("agentId").and_then(Value::as_str);

    agent.is_some_and(|id| !id.is_empty())
        && line.get("parentUuid") == Some(&Value::Null)
        && line.get("isMeta") != Some(&Value::Bool(true))
}

/// What a `user` line holding one tool result says of its call.
fn answer(line: &Map<String, Value>, blocks: &[Value]) -> Option<Answer> {
    let [block] = blocks else {
        return None;
    };
    let call = block["tool_use_id"].as_str()?.to_owned();
    let result = line.get("toolUseResult")?;
    let id = |key: &str| {
        result[key]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    if let Some(agent) = id("resumedAgentId").or_else(|| id("revivedAgentId")) {
        return Some(Answer::Started {
            call,
            agent,
            continued: true,
        });
    }
    if let Some(agent) = id("agentId") {
        let background = result["isAsync"] == true || result["status"] == "async_launched";
        return Some(if background {
            Answer::Started {
                call,
                agent,
                continued: false,
            }
        } else {
            Answer::Report { call, agent }
        });
    }

    id("backgroundTaskId").map(|_| Answer::Background { call })
}

#[cfg(test)]
mod tests;
