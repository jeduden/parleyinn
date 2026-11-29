//! `make`'s work (ENG-42): the results the editing run recorded, bound
//! to the list of checks, and the receipt its node signs over them.

use std::fmt;

use key::KeyError;
use key::signing::DeviceKey;
use record::digest::Digest;

use super::list::CheckList;
use super::receipt::{Body, CLAIM, Outcome, Receipt, Review};

/// What a receipt is made from.
pub(crate) struct Inputs<'a> {
    pub(crate) list: &'a CheckList,
    pub(crate) commit: &'a str,
    pub(crate) tree: &'a str,
    pub(crate) results: &'a [(String, i32)],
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
    /// A results line is not `<name> <exit status>`.
    BadResult { line: usize },
    /// A check has two results.
    Duplicate { name: String },
    /// A result names a check the list does not hold.
    NotListed { name: String },
    /// The review outcome is not text.
    ReviewNotText,
    /// The key cannot sign the body.
    Sign(KeyError),
}

impl fmt::Display for MakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadResult { line } => {
                write!(f, "results line {line} is not \"<name> <exit status>\"")
            }
            Self::Duplicate { name } => write!(f, "results hold {name} twice"),
            Self::NotListed { name } => {
                write!(f, "result {name} is not a check of the list of checks")
            }
            Self::ReviewNotText => f.write_str("the review outcome is not text"),
            Self::Sign(e) => write!(f, "sign the receipt: {e}"),
        }
    }
}

impl std::error::Error for MakeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sign(e) => Some(e),
            _ => None,
        }
    }
}

/// The results `bytes` hold: a line each, `<name> <exit status>`, empty
/// lines and `#` lines aside.
///
/// # Errors
///
/// Fails on a line of another shape and on a check named twice.
pub(crate) fn parse_results(bytes: &[u8]) -> Result<Vec<(String, i32)>, MakeError> {
    let text = String::from_utf8_lossy(bytes);
    let mut out: Vec<(String, i32)> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || MakeError::BadResult { line: i + 1 };
        let mut fields = line.split_whitespace();
        let (Some(name), Some(status), None) = (fields.next(), fields.next(), fields.next()) else {
            return Err(bad());
        };
        let status: i32 = status.parse().map_err(|_| bad())?;
        if out.iter().any(|(n, _)| n == name) {
            return Err(MakeError::Duplicate {
                name: name.to_owned(),
            });
        }
        out.push((name.to_owned(), status));
    }

    Ok(out)
}

/// Each result, in the list's order, bound to its entry.
///
/// Every result is a `claim` in this first cut: the check's capture is
/// not yet bound to the receipt, so nothing yet shows the check ran as a
/// tool call of the editing run, and a receipt never raises a result's
/// evidence class (§1.2). `own check` waits for that binding.
fn outcomes(inputs: &Inputs) -> Result<Vec<Outcome>, MakeError> {
    if let Some((name, _)) = inputs
        .results
        .iter()
        .find(|(name, _)| inputs.list.find(name).is_none())
    {
        return Err(MakeError::NotListed { name: name.clone() });
    }

    Ok(inputs
        .list
        .checks
        .iter()
        .filter_map(|check| {
            let (_, status) = inputs.results.iter().find(|(n, _)| *n == check.name)?;
            Some(Outcome {
                name: check.name.clone(),
                entry_digest: check.entry_digest,
                exit_status: *status,
                evidence_class: CLAIM.to_owned(),
            })
        })
        .collect())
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
/// Fails on a result the list does not hold and on a review outcome that
/// is not text.
pub(crate) fn body(inputs: &Inputs) -> Result<Body, MakeError> {
    Ok(Body {
        commit: inputs.commit.to_owned(),
        tree: inputs.tree.to_owned(),
        list_digest: inputs.list.digest,
        results: outcomes(inputs)?,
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
mod tests;
