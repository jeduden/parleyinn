//! `make`'s work (ENG-42): each check's capture from the editing run's
//! record, bound to its entry in the list of checks, and the receipt its
//! node signs over them.

use std::collections::BTreeMap;
use std::fmt;

use key::KeyError;
use key::signing::DeviceKey;
use record::digest::Digest;

use super::captures::Capture;
use super::list::{Check, CheckList};
use super::receipt::{Body, CLAIM, OWN_CHECK, Origin, Outcome, Receipt, Review};

/// A check's capture, with the tree it was executed on: none while
/// unbound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Captured {
    pub(crate) capture: Capture,
    pub(crate) tree: Option<String>,
}

/// What a receipt is made from.
pub(crate) struct Inputs<'a> {
    pub(crate) list: &'a CheckList,
    pub(crate) commit: &'a str,
    pub(crate) tree: &'a str,
    /// Each captured check's capture, by the check's name.
    pub(crate) captured: &'a BTreeMap<String, Captured>,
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
    /// The key cannot sign the body.
    Sign(KeyError),
}

impl fmt::Display for MakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReviewNotText => f.write_str("the review outcome is not text"),
            Self::Sign(e) => write!(f, "sign the receipt: {e}"),
        }
    }
}

impl std::error::Error for MakeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sign(e) => Some(e),
            Self::ReviewNotText => None,
        }
    }
}

/// The result `captured` gives `check` on `tree`, exactly as recorded:
/// `own check` on the tree it was bound to, and `claim` while unbound,
/// as a receipt never raises a result's evidence class (ENG-42). A
/// capture bound to another tree is no result for this commit.
fn fresh(check: &Check, captured: &Captured, tree: &str) -> Option<Outcome> {
    let class = match captured.tree.as_deref() {
        None => CLAIM,
        Some(bound) if bound == tree => OWN_CHECK,
        Some(_) => return None,
    };

    Some(Outcome {
        name: check.name.clone(),
        entry_digest: check.entry_digest,
        passed: captured.capture.passed,
        tree: captured.tree.clone(),
        evidence_class: class.to_owned(),
        origin: Origin::Fresh,
        capture: captured.capture.result,
    })
}

/// Each check's result, in the list's order: a check with no capture
/// for this commit has none.
fn outcomes(inputs: &Inputs) -> Vec<Outcome> {
    inputs
        .list
        .checks
        .iter()
        .filter_map(|check| fresh(check, inputs.captured.get(&check.name)?, inputs.tree))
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
/// Fails on a review outcome that is not text.
pub(crate) fn body(inputs: &Inputs) -> Result<Body, MakeError> {
    Ok(Body {
        commit: inputs.commit.to_owned(),
        tree: inputs.tree.to_owned(),
        list_digest: inputs.list.digest,
        results: outcomes(inputs),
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
    Receipt::sign(key, body(inputs)?).map_err(MakeError::Sign)
}

#[cfg(test)]
pub(crate) mod tests;
