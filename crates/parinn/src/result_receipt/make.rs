//! `make`'s work (ENG-42): each check's result in the runs its node
//! recorded, bound to its entry in the list of checks, and the receipt
//! its node signs over them.

use std::collections::BTreeMap;
use std::fmt;

use audit::entry::{Counter, Kind, Occurrence};
use key::KeyError;
use key::signing::{DeviceKey, PublicKey};
use record::digest::Digest;

use super::check_events::CheckEvents;
use super::list::{Check, ListOfChecks};
use super::receipt::{Body, CLAIM, CheckResult, OWN_CHECK, Receipt, Reuse, Review};
use super::worktree_matches::Unbound;

/// The operation `make`'s audit entries name.
pub(crate) const OP: &str = "result-receipt make";

/// A check's events, with the tree it was executed on, or why its result
/// is `unbound`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckOnTree {
    pub(crate) events: CheckEvents,
    pub(crate) tree: Result<String, Unbound>,
}

/// The candidate that stands for a check on `tree` (ENG-42, I10): one
/// bound to `tree` before an unbound one, and never one bound to another
/// tree; among equals a failing one before a passing one, so a receipt
/// never holds a pass a recorded failure contradicts; then the greatest
/// call address, writer id first, then seq, so the choice never depends
/// on the order candidates were read in.
pub(crate) fn choose(
    candidates: impl IntoIterator<Item = CheckOnTree>,
    tree: &str,
) -> Option<CheckOnTree> {
    candidates
        .into_iter()
        .filter(|c| match &c.tree {
            Ok(bound) => bound == tree,
            Err(_) => true,
        })
        .max_by_key(|c| (c.tree.is_ok(), !c.events.passed, c.events.call))
}

/// What a receipt is made from.
pub(crate) struct Inputs<'a> {
    pub(crate) list: &'a ListOfChecks,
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

/// Why `make` reuses nothing from the earlier receipt it was given. It
/// still signs, and still names that receipt by its digest (ENG-42).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotReused {
    /// It does not read under the strict schema.
    Unreadable,
    /// A key other than this node's signed it.
    OtherSigner,
    /// Its signature does not verify: a byte of it changed.
    Unverified,
}

impl NotReused {
    /// Its fixed detail in the audit log.
    pub(crate) fn detail(self) -> &'static str {
        match self {
            Self::Unreadable => "nothing reused: the earlier receipt does not read",
            Self::OtherSigner => "nothing reused: another key signed the earlier receipt",
            Self::Unverified => "nothing reused: the earlier receipt's signature does not verify",
        }
    }

    /// Its audit entry, counted under `result_receipt_not_reused` (I6).
    pub(crate) fn occurrence(self) -> Occurrence<'static> {
        Occurrence::Degraded {
            kind: Kind::Dropped,
            counter: Counter::ResultReceiptNotReused,
            operation: OP,
            detail: self.detail(),
        }
    }
}

/// A receipt `make` signed, and why it reused nothing from the earlier
/// receipt it was given, when it reused nothing from one.
#[derive(Debug)]
pub(crate) struct Signed {
    pub(crate) receipt: Receipt,
    pub(crate) not_reused: Option<NotReused>,
}

/// The result `found` gives `check` on `tree`, exactly as recorded:
/// `own check` on the tree it was bound to, and `claim` while unbound,
/// as a receipt never raises a result's evidence class (ENG-42). A
/// result bound to another tree is no result for this commit.
fn fresh(check: &Check, found: &CheckOnTree, tree: &str) -> Option<CheckResult> {
    let class = match &found.tree {
        Err(_) => CLAIM,
        Ok(bound) if bound == tree => OWN_CHECK,
        Ok(_) => return None,
    };

    Some(CheckResult {
        name: check.name.clone(),
        entry_digest: check.entry_digest,
        passed: found.events.passed,
        tree: found.tree.clone().ok(),
        evidence_class: class.to_owned(),
        reuse: Reuse::Fresh,
    })
}

/// The result `earlier` holds for `check`'s entry on `tree`, a bound
/// tree, copied as reused and keeping its class.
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
/// spell, when it reads and verifies under `signer`, this node's own
/// key, so a receipt handed in never raises a class. None when none is
/// named.
///
/// # Errors
///
/// Names why nothing may be reused from the receipt `bytes` spell.
pub(crate) fn earlier(
    bytes: Option<&[u8]>,
    signer: &PublicKey,
) -> Result<Option<Receipt>, NotReused> {
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    let earlier = Receipt::parse(bytes).map_err(|_| NotReused::Unreadable)?;
    if earlier.public != *signer {
        return Err(NotReused::OtherSigner);
    }
    earlier.verify().map_err(|_| NotReused::Unverified)?;

    Ok(Some(earlier))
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

/// The body to sign, reusing results from `earlier` only.
///
/// # Errors
///
/// Fails on a review outcome that is not text.
pub(crate) fn body(inputs: &Inputs, earlier: Option<&Receipt>) -> Result<Body, MakeError> {
    Ok(Body {
        commit: inputs.commit.to_owned(),
        tree: inputs.tree.to_owned(),
        list_digest: inputs.list.digest,
        results: check_results(inputs, earlier),
        review: inputs.review.map(review).transpose()?,
        reviewer_definitions: inputs.reviewer_definitions.map(|b| Digest::of(&[b])),
        follows: inputs.follows.map(|bytes| Digest::of(&[bytes])),
        executable: inputs.executable,
    })
}

/// The receipt `key` signs over `inputs`. An earlier receipt nothing may
/// be reused from stops no receipt: `make` signs every commit it is asked
/// for (ENG-42), and says why it reused nothing.
///
/// # Errors
///
/// As [`body`], and when the key cannot sign.
pub(crate) fn make(key: &DeviceKey, inputs: &Inputs) -> Result<Signed, MakeError> {
    let (earlier, not_reused) = match earlier(inputs.follows, &key.public()) {
        Ok(earlier) => (earlier, None),
        Err(why) => (None, Some(why)),
    };
    let receipt = Receipt::sign(key, body(inputs, earlier.as_ref())?).map_err(MakeError::Sign)?;

    Ok(Signed {
        receipt,
        not_reused,
    })
}

#[cfg(test)]
pub(crate) mod tests;
