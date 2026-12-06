//! The restore block a `SessionStart` hook returns after a compaction
//! (INJ-01, INJ-08). Built by the `restore_block` crate from trusted
//! text alone: nothing a stored event says reaches it (I2).

use administration::act;
use administration::home::Home;
use administration::node::Node;
use administration::pin;
use restore_block::block;
use store::Store;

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
    block(&pin::pins(&acts)).map(|b| answer(b.as_str()))
}

/// The answer of a `SessionStart` after a compaction in `home`: empty
/// when the home does not read, so the hook fails open (I9). The store
/// is left uncheckpointed, as every hook handler leaves it.
pub(crate) fn of(home: &Home) -> String {
    let store = Store::open(&home.store()).and_then(Store::without_checkpoint_on_close);
    let opened = store.ok().and_then(|store| {
        let node = Node::find(home, &store).ok()?;
        after_compaction(&store, &node)
    });

    opened.unwrap_or_default()
}

#[cfg(test)]
mod tests;
