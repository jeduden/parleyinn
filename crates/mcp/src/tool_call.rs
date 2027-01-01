//! The run that made a tool call (PRV-14). A `tools/call` names no run,
//! only its tool-use id (`_meta` `claudecode/toolUseId`, ASM-21); the
//! transcript line carrying that id names the run. The server finds the
//! run only that way, through what its ingest has read, waiting for
//! ingest to read the line at most [`WAIT`]; never from the call's
//! arguments or any other field.

use std::time::Duration;

use serde_json::Value;

/// How long a call waits for ingest to read the line carrying its
/// tool-use id (PRV-14, OQ-54).
pub const WAIT: Duration = Duration::from_secs(2);

/// Where a call's tool-use id is.
const TOOL_USE_ID: &str = "claudecode/toolUseId";

/// What finds runs by tool-use id: the MCP server's live ingest
/// (REC-13).
pub trait Runs {
    /// Whether ingest serves runs: whether the server holds a session
    /// binding and capture is on (ADM-02). While it does not, a call is
    /// served under no run.
    fn serving(&self) -> bool;

    /// Whether the server holds a session binding (REC-13), which it keeps
    /// while capture is off, when it serves no run.
    fn holds_session_binding(&self) -> bool {
        self.serving()
    }

    /// The runs whose transcript lines carry `tool_use_id`, waiting at most
    /// `wait` while ingest has read none, or has lines left to read that may
    /// carry it too.
    fn find(&self, tool_use_id: &str, wait: Duration) -> Looked;
}

/// What looking for the runs of a tool-use id came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    /// The runs whose lines ingest read carrying the id.
    pub runs: Vec<String>,
    /// Whether ingest still had lines to read as the wait ended, one of
    /// which may be another run's that carries the id too.
    pub unread: bool,
    /// How long it waited.
    pub waited: Duration,
}

/// Why a call's run cannot be found, each counted on its own (I6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The call carries no tool-use id.
    NoToolUseId,
    /// No line ingest read carried its tool-use id within [`WAIT`].
    NotFound,
    /// Lines of two runs carry its tool-use id, or may: one run's does, and
    /// ingest had lines left to read once [`WAIT`] passed.
    Ambiguous,
}

impl Cause {
    /// The cause as the log names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoToolUseId => "no tool-use id",
            Self::NotFound => "no line carries the tool-use id",
            Self::Ambiguous => "lines of two runs carry, or may carry, the tool-use id",
        }
    }

    /// The fixed text the call is refused with.
    #[must_use]
    pub fn refusal(self) -> &'static str {
        match self {
            Self::NoToolUseId => {
                "the call carries no tool-use id, so the run that made it cannot be found"
            }
            Self::NotFound => {
                "no transcript line carried the call's tool-use id within 2 s, so the run that made it cannot be found"
            }
            Self::Ambiguous => {
                "transcript lines of two runs carry the call's tool-use id, or may, as some were still unread after 2 s, so the run that made it cannot be told"
            }
        }
    }
}

/// What finding one call's run came to, for the caller to log and, when
/// refused, to count and audit (PRV-14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The call's tool-use id, when it carries one.
    pub tool_use_id: Option<String>,
    /// The run found, none for a call served under no run, or why the
    /// call is refused.
    pub run: Result<Option<String>, Cause>,
    /// How long the call waited for ingest.
    pub waited: Duration,
}

/// The run of the call whose params are `params`, found through `runs`:
/// none, and no line looked for, while those serve no run.
#[must_use]
pub fn find(runs: Option<&dyn Runs>, params: &Value) -> Found {
    let id = params["_meta"][TOOL_USE_ID]
        .as_str()
        .filter(|id| !id.is_empty());
    let (run, waited) = match (runs.filter(|runs| runs.serving()), id) {
        (None, _) => (Ok(None), Duration::ZERO),
        (Some(_), None) => (Err(Cause::NoToolUseId), Duration::ZERO),
        (Some(runs), Some(id)) => {
            let Looked {
                runs: mut found,
                unread,
                waited,
            } = runs.find(id, WAIT);
            found.sort();
            found.dedup();
            let run = match found.len() {
                0 => Err(Cause::NotFound),
                1 if !unread => Ok(Some(found.remove(0))),
                _ => Err(Cause::Ambiguous),
            };

            (run, waited)
        }
    };

    Found {
        tool_use_id: id.map(str::to_owned),
        run,
        waited,
    }
}

#[cfg(test)]
mod tests;
