//! Whether the recovery key the node keeps is the one its device key's
//! key event commits to (OPS-03, PRV-17). Only a rotation or a
//! revocation uses that key, so without this check a lost or replaced
//! one goes unseen until it is needed. It reads the key store and the
//! record and changes neither.

use key::KeyError;
use key::key_event::KeyEvent;
use key::key_store::{Entry, KeyStore};
use key::recovery_key::{RecoveryKey, RecoveryKeyDigest};
use record::event::EventKind;
use store::Store;

use crate::AdminError;
use crate::home::Home;
use crate::node::Node;

/// What the recovery key's entry holds.
#[derive(Debug)]
pub enum KeptRecoveryKey {
    /// The recovery key the key event commits to.
    Kept,
    /// Nothing.
    Missing,
    /// Another recovery key, or text that spells none.
    Mismatched,
    /// Unknown: the key store is locked or cannot be read, or the key
    /// was not expanded.
    Unreadable(KeyError),
}

/// What the recovery key's entry of `home`'s key store holds; none
/// before a start finished, whose keys the next start still places.
///
/// # Errors
///
/// Fails when the store does, and when [`Node::find`] does.
pub fn check(home: &Home, store: &Store) -> Result<Option<KeptRecoveryKey>, AdminError> {
    check_in(home, home.key_store().as_ref(), store)
}

/// [`check`], the keys read from `keys`.
///
/// # Errors
///
/// As [`check`].
pub fn check_in(
    home: &Home,
    keys: &dyn KeyStore,
    store: &Store,
) -> Result<Option<KeptRecoveryKey>, AdminError> {
    if home.staged().exists() || store.seats()?.is_empty() {
        return Ok(None);
    }
    let committed = committed(&Node::find_in(keys, store)?, store)?;

    Ok(Some(match RecoveryKey::fetch(keys, &Entry::recovery()) {
        Ok(kept) if kept.public().digest() == committed => KeptRecoveryKey::Kept,
        Err(e) if e.is_missing() => KeptRecoveryKey::Missing,
        Err(
            e @ (KeyError::File { .. }
            | KeyError::Permissions { .. }
            | KeyError::Unavailable { .. }
            | KeyError::Expansion(_)),
        ) => KeptRecoveryKey::Unreadable(e),
        // An entry that spells no recovery key fails with an error that
        // may quote it, so that error goes no further (SEC-10).
        Ok(_) | Err(_) => KeptRecoveryKey::Mismatched,
    }))
}

/// The digest the newest key event of `node`'s device key commits to. A
/// key event that does not check as its `minted`, the one kind that has
/// shipped, commits to nothing: `parinn verify` reports it.
fn committed(node: &Node, store: &Store) -> Result<RecoveryKeyDigest, AdminError> {
    let key = node.device().public();
    store
        .contents(node.device_writer(), EventKind::KeyEvent)?
        .iter()
        .rev()
        .filter_map(|(_, content)| KeyEvent::from_value(content).ok())
        .find(|event| event.check_minted(&key).is_ok())
        .map(|event| event.recovery_key)
        .ok_or(AdminError::Node(
            "the device seat holds no key event of the device key",
        ))
}

#[cfg(test)]
mod tests;
