//! The restore block a `SessionStart` hook returns after a compaction
//! (INJ-01, INJ-08). Built by the `restore_block` crate from trusted
//! text alone: nothing a stored event says reaches it (I2).

use administration::act;
use administration::home::Home;
use administration::node::Node;
use administration::pin;
use audit::entry::{Counter, Kind, Occurrence};
use audit::log::Log;
use restore_block::{TrustedText, block};
use store::Store;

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

/// What a restore block's build left behind besides the block: the
/// pins left out, and why no block was built.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Built {
    pub answer: Option<String>,
    pub refused: usize,
}

/// The answer for a `SessionStart` after a compaction: a restore block
/// of the node's qualifying pins, none without any. A record that does
/// not read is an error naming what failed.
pub(crate) fn after_compaction(store: &Store, node: &Node) -> Result<Built, &'static str> {
    let acts = act::acts(store, node).map_err(|_| "acts not read")?;
    let built = block(&pin::pins(&acts));

    Ok(Built {
        answer: built.text.map(|b| answer(&b)),
        refused: built.refused,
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
        let _ = log.append(&occurrence, now);
    };
    let built = open(home).and_then(|(store, node)| after_compaction(&store, &node));

    report(built, &note)
}

/// The answer `built` gives, each failure and each pin left out noted.
fn report(
    built: Result<Built, &'static str>,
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
            built.answer.unwrap_or_default()
        }
        Err(detail) => {
            note(Counter::RestoreFailed, Kind::Failed, detail);
            String::new()
        }
    }
}

/// The store and node of `home`, as a hook leaves the store: not
/// checkpointed on close.
fn open(home: &Home) -> Result<(Store, Node), &'static str> {
    let store = Store::open(&home.store())
        .and_then(Store::without_checkpoint_on_close)
        .map_err(|_| "store not read")?;
    let node = Node::find(home, &store).map_err(|_| "node not found")?;

    Ok((store, node))
}

#[cfg(test)]
mod tests;
