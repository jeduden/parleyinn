//! `make`'s work (ENG-42): each check's result in the editing run's
//! record, bound to its entry in the list of checks, and the receipt its
//! node signs over them.

use std::collections::BTreeMap;
use std::fmt;

use key::KeyError;
use key::signing::{DeviceKey, PublicKey};
use record::digest::Digest;

use super::check_events::CheckEvents;
use super::list::{Check, CheckList};
use super::receipt::{Body, CLAIM, CheckResult, OWN_CHECK, Receipt, ReceiptError, Reuse, Review};

/// A check's events, with the tree it was executed on: none while
/// unbound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckOnTree {
    pub(crate) events: CheckEvents,
    pub(crate) tree: Option<String>,
}

/// What a receipt is made from.
pub(crate) struct Inputs<'a> {
    pub(crate) list: &'a CheckList,
    pub(crate) commit: &'a str,
    pub(crate) tree: &'a str,
    /// Each check's events in the record, by the check's name.
    pub(crate) found: &'a BTreeMap<String, CheckOnTree>,
    /// The review outcome file's bytes.
    pub(crate) review: Option<&'a [u8]>,
    /// The reviewer definitions file's bytes.
    pub(crate) reviewer_definitions: Option<&'a [u8]>,
    /// The earlier receipt file's bytes.
    pub(crate) follows: Option<&'a [u8]>,
    /// The digest of the executable that signs.
    pub(crate) executable: Digest,
}

/// Why a receipt is not made.
#[derive(Debug)]
pub(crate) enum MakeError {
    /// The review outcome is not text.
    ReviewNotText,
    /// The earlier receipt does not read.
    Earlier(ReceiptError),
    /// The key cannot sign the body.
    Sign(KeyError),
}

impl fmt::Display for MakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReviewNotText => f.write_str("the review outcome is not text"),
            Self::Earlier(e) => write!(f, "read the earlier receipt: {e}"),
            Self::Sign(e) => write!(f, "sign the receipt: {e}"),
        }
    }
}

impl std::error::Error for MakeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sign(e) => Some(e),
            Self::Earlier(e) => Some(e),
            Self::ReviewNotText => None,
        }
    }
}

/// The result `found` gives `check` on `tree`, exactly as recorded:
/// `own check` on the tree it was bound to, and `claim` while unbound,
/// as a receipt never raises a result's evidence class (ENG-42). A
/// result bound to another tree is no result for this commit.
fn fresh(check: &Check, found: &CheckOnTree, tree: &str) -> Option<CheckResult> {
    let class = match found.tree.as_deref() {
        None => CLAIM,
        Some(bound) if bound == tree => OWN_CHECK,
        Some(_) => return None,
    };

    Some(CheckResult {
        name: check.name.clone(),
        entry_digest: check.entry_digest,
        passed: found.events.passed,
        tree: found.tree.clone(),
        evidence_class: class.to_owned(),
        reuse: Reuse::Fresh,
        address: found.events.result,
    })
}

/// The result `earlier` holds for `check`'s entry on `tree`, a bound
/// tree, copied as reused and keeping its class and address.
fn reused(check: &Check, earlier: &Receipt, tree: &str) -> Option<CheckResult> {
    let found = earlier
        .body
        .results
        .iter()
        .find(|r| r.entry_digest == check.entry_digest && r.tree.as_deref() == Some(tree))?;

    Some(CheckResult {
        reuse: Reuse::Reused,
        ..found.clone()
    })
}

/// The earlier receipt results may be reused from: the one `bytes`
/// spell, when it verifies under `signer`, this node's own key, so a
/// receipt handed in never raises a class. None when none is named.
///
/// # Errors
///
/// Fails when the earlier receipt does not read.
fn earlier(bytes: Option<&[u8]>, signer: &PublicKey) -> Result<Option<Receipt>, MakeError> {
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    let earlier = Receipt::parse(bytes).map_err(MakeError::Earlier)?;
    let own = earlier.public == *signer && earlier.verify().is_ok();

    Ok(own.then_some(earlier))
}

/// Each check's result, in the list's order: its fresh events for this
/// commit, or else the earlier receipt's result for its entry on this
/// tree; a check with neither has none.
fn check_results(inputs: &Inputs, earlier: Option<&Receipt>) -> Vec<CheckResult> {
    inputs
        .list
        .checks
        .iter()
        .filter_map(|check| {
            inputs
                .found
                .get(&check.name)
                .and_then(|c| fresh(check, c, inputs.tree))
                .or_else(|| reused(check, earlier?, inputs.tree))
        })
        .collect()
}

/// The review outcome exactly as the file wrote it, with its digest.
fn review(bytes: &[u8]) -> Result<Review, MakeError> {
    let content = std::str::from_utf8(bytes).map_err(|_| MakeError::ReviewNotText)?;

    Ok(Review {
        digest: Digest::of(&[bytes]),
        content: content.to_owned(),
    })
}

/// The body to sign.
///
/// # Errors
///
/// Fails on a review outcome that is not text and an earlier receipt
/// that does not read.
pub(crate) fn body(inputs: &Inputs, signer: &PublicKey) -> Result<Body, MakeError> {
    let earlier = earlier(inputs.follows, signer)?;

    Ok(Body {
        commit: inputs.commit.to_owned(),
        tree: inputs.tree.to_owned(),
        list_digest: inputs.list.digest,
        results: check_results(inputs, earlier.as_ref()),
        review: inputs.review.map(review).transpose()?,
        reviewer_definitions: inputs.reviewer_definitions.map(|b| Digest::of(&[b])),
        follows: inputs.follows.map(|bytes| Digest::of(&[bytes])),
        executable: inputs.executable,
    })
}

/// The receipt `key` signs over `inputs`.
///
/// # Errors
///
/// As [`body`], and when the key cannot sign.
pub(crate) fn make(key: &DeviceKey, inputs: &Inputs) -> Result<Receipt, MakeError> {
    Receipt::sign(key, body(inputs, &key.public())?).map_err(MakeError::Sign)
}

#[cfg(test)]
pub(crate) mod tests;
