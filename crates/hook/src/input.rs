//! The hook input decoder (SEC-05, SEC-16, REC-26). A hook input is
//! held to 1 MiB and depth 64 before it is parsed, must be one JSON
//! object, and each field a handler uses must pass the schema: text,
//! an id a plain id, a flag a boolean, and `hook_event_name` the hook
//! that runs. Only then are its keys checked against the recorded hook
//! input shapes, where a difference is format drift: kept, counted and
//! audited by the caller, the handler still recording what it can.
//! Nothing here reads a file, a clock or randomness.
//!
//! A tool call's hook input (`PreToolUse`, `PostToolUse`) is read only
//! for what REC-27 uses (§9.1): its `session_id`, its `agent_id` when a
//! subagent made the call (ASM-24), `tool_name`, `tool_use_id`, and its
//! `tool_input`'s `command` and `run_in_background`. Its
//! `tool_response`, its `agent_type`, its paths and every other field
//! stay unread. A `SessionEnd` hook input is read for its `session_id`
//! alone, never its `reason` or a path (REC-28).

use std::fmt;

use serde_json::{Map, Value};
use transcript::Drift;

use crate::{Failure, HOOK_INPUT_LIMIT, Hook, NESTING_LIMIT, shape};

/// The longest id the schema takes (`session_id`, `prompt_id`,
/// `tool_use_id`, `agent_id`).
pub const ID_LIMIT: usize = 128;

/// The fields of a hook input a handler uses, each as the schema took
/// it; a field the input lacks is none. Its `Debug` shows neither the
/// prompt nor the command, model-written or typed text no log may hold
/// (ENG-05, PRV-08).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct HookInput {
    pub session_id: Option<String>,
    pub transcript_path: Option<String>,
    pub cwd: Option<String>,
    /// How a harness session started (`SessionStart`): `fork` makes it a
    /// fork observation (REC-04).
    pub source: Option<String>,
    pub prompt_id: Option<String>,
    /// The prompt's text (`UserPromptSubmit`), which only a prompt
    /// commitment keeps (PRV-08).
    pub prompt: Option<String>,
    /// The tool a tool call's hook input names (`PreToolUse`,
    /// `PostToolUse`).
    pub tool_name: Option<String>,
    /// The tool call's tool-use id, a plain id.
    pub tool_use_id: Option<String>,
    /// The harness's agent id of the subagent that made the tool call, a
    /// plain id; none for a call of the harness session's main run
    /// (ASM-24).
    pub agent_id: Option<String>,
    /// The tool call's `tool_input.command`: model-written text, used to
    /// tell a planned check's call and never kept (PRV-08).
    pub command: Option<String>,
    /// The tool call's `tool_input.run_in_background`.
    pub run_in_background: Option<bool>,
}

/// What `Debug` shows of a text it keeps out.
const REDACTED: &str = "<redacted>";

impl fmt::Debug for HookInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HookInput")
            .field("session_id", &self.session_id)
            .field("transcript_path", &self.transcript_path)
            .field("cwd", &self.cwd)
            .field("source", &self.source)
            .field("prompt_id", &self.prompt_id)
            .field("prompt", &self.prompt.as_ref().map(|_| REDACTED))
            .field("tool_name", &self.tool_name)
            .field("tool_use_id", &self.tool_use_id)
            .field("agent_id", &self.agent_id)
            .field("command", &self.command.as_ref().map(|_| REDACTED))
            .field("run_in_background", &self.run_in_background)
            .finish()
    }
}

/// A hook input that passed the schema, with its format drift when its
/// keys differ from every supported version's recorded shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub input: HookInput,
    pub drift: Option<Drift>,
}

/// Decodes `text`, the hook input of `hook`.
///
/// # Errors
///
/// [`Failure::TooLarge`] past 1 MiB and [`Failure::TooDeep`] past depth
/// 64, before it is parsed; [`Failure::Malformed`] for anything but one
/// JSON object; [`Failure::Invalid`] when a field fails the schema.
pub fn decode(hook: Hook, text: &str) -> Result<Decoded, Failure> {
    if text.len() > HOOK_INPUT_LIMIT {
        return Err(Failure::TooLarge);
    }
    if depth(text) > NESTING_LIMIT {
        return Err(Failure::TooDeep);
    }
    let Ok(Value::Object(object)) = serde_json::from_str::<Value>(text) else {
        return Err(Failure::Malformed);
    };
    let input = schema(hook, &object)?;

    Ok(Decoded {
        input,
        drift: shape::drift(hook, &object),
    })
}

/// The fields of `object` a handler of `hook` uses, each checked
/// against the schema.
fn schema(hook: Hook, object: &Map<String, Value>) -> Result<HookInput, Failure> {
    match object.get("hook_event_name") {
        None => {}
        Some(Value::String(name)) if name == hook.name() => {}
        Some(_) => return Err(Failure::Invalid),
    }
    if matches!(
        hook,
        Hook::PreToolUse | Hook::PostToolUse | Hook::PostToolUseFailure
    ) {
        return tool_call(object);
    }
    if hook == Hook::SessionEnd {
        // Its harness session alone: never its `reason` or a path
        // (PRV-08, REC-28).
        return Ok(HookInput {
            session_id: text(object, "session_id", true)?,
            ..HookInput::default()
        });
    }

    Ok(HookInput {
        session_id: text(object, "session_id", true)?,
        transcript_path: text(object, "transcript_path", false)?,
        cwd: text(object, "cwd", false)?,
        source: text(object, "source", false)?,
        prompt_id: text(object, "prompt_id", true)?,
        prompt: text(object, "prompt", false)?,
        ..HookInput::default()
    })
}

/// The fields of `object`, a tool call's hook input, that REC-27 uses
/// (§9.1), each checked against the schema; nothing else of it is read.
fn tool_call(object: &Map<String, Value>) -> Result<HookInput, Failure> {
    let tool_input = match object.get("tool_input") {
        None => None,
        Some(Value::Object(fields)) => Some(fields),
        Some(_) => return Err(Failure::Invalid),
    };
    let (command, run_in_background) = match tool_input {
        None => (None, None),
        Some(fields) => (
            text(fields, "command", false)?,
            flag(fields, "run_in_background")?,
        ),
    };

    Ok(HookInput {
        session_id: text(object, "session_id", true)?,
        tool_name: text(object, "tool_name", false)?,
        tool_use_id: text(object, "tool_use_id", true)?,
        agent_id: text(object, "agent_id", true)?,
        command,
        run_in_background,
        ..HookInput::default()
    })
}

/// The text field `name` of `object`, none when it lacks one.
///
/// # Errors
///
/// [`Failure::Invalid`] for a field that is no text, or, when `id`,
/// no plain id.
fn text(object: &Map<String, Value>, name: &str, id: bool) -> Result<Option<String>, Failure> {
    match object.get(name) {
        None => Ok(None),
        Some(Value::String(text)) if !id || plain_id(text) => Ok(Some(text.clone())),
        Some(_) => Err(Failure::Invalid),
    }
}

/// The boolean field `name` of `object`, none when it lacks one.
///
/// # Errors
///
/// [`Failure::Invalid`] for a field that is no boolean.
fn flag(object: &Map<String, Value>, name: &str) -> Result<Option<bool>, Failure> {
    match object.get(name) {
        None => Ok(None),
        Some(Value::Bool(on)) => Ok(Some(*on)),
        Some(_) => Err(Failure::Invalid),
    }
}

/// Whether `text` is a plain id: 1 to [`ID_LIMIT`] letters, digits,
/// `.`, `_` and `-`, so it can stand in a structural field.
#[must_use]
pub fn plain_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= ID_LIMIT
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
}

/// The deepest `text`'s brackets nest, counting only those outside
/// JSON strings; a stray closing bracket counts nothing.
fn depth(text: &str) -> usize {
    let (mut deepest, mut open) = (0, 0usize);
    let (mut in_string, mut escaped) = (false, false);
    for b in text.bytes() {
        if in_string {
            match (escaped, b) {
                (true, _) => escaped = false,
                (false, b'\\') => escaped = true,
                (false, b'"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' | b'[' => {
                open += 1;
                deepest = deepest.max(open);
            }
            b'}' | b']' => open = open.saturating_sub(1),
            _ => {}
        }
    }

    deepest
}

#[cfg(test)]
mod tests;
