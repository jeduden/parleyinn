//! The restore block a `SessionStart` hook returns after a compaction
//! (INJ-01, INJ-08). Built only from [`TrustedText`] and fixed text
//! ParleyInn ships: nothing a stored event says reaches it (I2).

use administration::act;
use administration::node::Node;
use administration::pin::{self, TrustedText};
use store::Store;

/// The block's opening delimiter (INJ-08).
const OPEN: &str = "<parinn-restore>";
/// The block's closing delimiter (INJ-08).
const CLOSE: &str = "</parinn-restore>";
/// Fixed text ahead of the pins.
const PINS_HEADING: &str = "Pins your principal set, restored verbatim:";

/// The restore block that holds `pins`, none when there are none.
pub(crate) fn block(pins: &[TrustedText]) -> Option<String> {
    if pins.is_empty() {
        return None;
    }
    let lines: Vec<String> = pins
        .iter()
        .map(|p| format!("- [{}] {}", p.pin_type(), p.text()))
        .collect();

    Some(format!(
        "{OPEN}\n{PINS_HEADING}\n{}\n{CLOSE}",
        lines.join("\n")
    ))
}

/// The hook answer for a restore block: the harness's `SessionStart`
/// output carrying it as additional context.
pub(crate) fn answer(block: &str) -> String {
    serde_json::json!({
        "hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": block,
        }
    })
    .to_string()
}

/// The answer for a `SessionStart` after a compaction: a restore block
/// of the node's qualifying pins, none without any. A store that does
/// not read gives none and the hook fails open (I9).
pub(crate) fn after_compaction(store: &Store, node: &Node) -> Option<String> {
    let acts = act::acts(store, node).ok()?;
    let trusted: Vec<TrustedText> = pin::pins(&acts)
        .iter()
        .filter_map(|p| p.trusted())
        .collect();

    block(&trusted).map(|b| answer(&b))
}

#[cfg(test)]
mod tests;
