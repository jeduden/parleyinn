//! The restore block a `SessionStart` hook returns after a compaction
//! (INJ-01, INJ-08). Built by the `restore_block` crate from trusted
//! text alone: nothing a stored event says reaches it (I2).

use administration::act;
use administration::home::Home;
use administration::node::Node;
use administration::pin;
use audit::entry::{Counter, Kind, Occurrence};
use audit::log::Log;
use restore_block::{TrustedText, block, pin_lines};
use std::fmt;
use store::{Store, StoreError};

use administration::AdminError;

/// The hook answer for a restore block: the harness's `SessionStart`
/// output carrying it as additional context.
pub(crate) fn answer(block: &TrustedText) -> String {
    serde_json::json!({
        "hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": block.as_str(),
        }
    })
    .to_string()
}

/// Why a restore block could not be built, with the cause kept (ENG-04).
#[derive(Debug)]
pub(crate) enum RestoreError {
    Store(StoreError),
    Node(AdminError),
    Acts(AdminError),
}

impl RestoreError {
    /// The fixed words the audit log holds for it.
    fn detail(&self) -> &'static str {
        match self {
            Self::Store(_) => "store not read",
            Self::Node(_) => "node not found",
            Self::Acts(_) => "acts not read",
        }
    }
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.detail(), self.source_text())
    }
}

impl RestoreError {
    fn source_text(&self) -> String {
        match self {
            Self::Store(e) => e.to_string(),
            Self::Node(e) | Self::Acts(e) => e.to_string(),
        }
    }
}

impl std::error::Error for RestoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(e) => Some(e),
            Self::Node(e) | Self::Acts(e) => Some(e),
        }
    }
}

/// What a restore block's build gives: the hook answer carrying the
/// block, and how many pins it left out.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Built {
    pub answer: String,
    pub refused: usize,
}

/// The answer for a `SessionStart` after a compaction: a restore block
/// of the node's qualifying pins and the recall hint, the hint alone
/// without any pin. A record that does not read is an error naming what
/// failed.
pub(crate) fn after_compaction(store: &Store, node: &Node) -> Result<Built, RestoreError> {
    let acts = act::acts(store, node).map_err(RestoreError::Acts)?;
    let pins = pin_lines(&pin::pins(&acts));

    Ok(Built {
        answer: answer(&block(&pins.lines)),
        refused: pins.refused,
    })
}

/// The answer of a `SessionStart` after a compaction in `home`, empty
/// when there is no block. The hook fails open (I9), and each failure
/// and each pin left out is audited and counted (I6).
pub(crate) fn of(home: &Home, now: u64) -> String {
    let log = Log::new(home.audit());
    let note = |counter, kind, detail| {
        let occurrence = Occurrence::Degraded {
            kind,
            counter,
            operation: "hook SessionStart",
            detail,
        };
        let audited = log.append(&occurrence, now);
        let _ = audited.map_err(|e| tracing::warn!(error = %e, "audit a restore refusal"));
    };
    let built = open(home).and_then(|(store, node)| after_compaction(&store, &node));

    report(built, &note)
}

/// The answer `built` gives, each failure and each pin left out noted.
fn report(
    built: Result<Built, RestoreError>,
    note: &dyn Fn(Counter, Kind, &'static str),
) -> String {
    match built {
        Ok(built) => {
            for _ in 0..built.refused {
                note(
                    Counter::RestorePinRefused,
                    Kind::Rejected,
                    "pin text no longer passes the pin bounds",
                );
            }
            built.answer
        }
        Err(error) => {
            tracing::warn!(error = %error, "build the restore block");
            note(Counter::RestoreFailed, Kind::Failed, error.detail());
            String::new()
        }
    }
}

/// The store and node of `home`, as a hook leaves the store: not
/// checkpointed on close.
fn open(home: &Home) -> Result<(Store, Node), RestoreError> {
    let store = Store::open(&home.store())
        .and_then(Store::without_checkpoint_on_close)
        .map_err(RestoreError::Store)?;
    let node = Node::find(home, &store).map_err(RestoreError::Node)?;

    Ok((store, node))
}

#[cfg(test)]
mod tests;
