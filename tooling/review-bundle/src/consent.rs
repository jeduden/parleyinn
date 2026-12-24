//! The stakeholder's consent (ENG-21): a `/consent` comment consents to
//! the diffs the review listed before it, each file by the digest of its
//! diff, so a merge of main keeps it and an edit of the file voids it.
//!
//! Which comments count is the workflow's to decide
//! (`scripts/review-collect-comments.sh`); this module reads what it
//! kept, a JSON array of `{"author", "at", "files"}`, where `files`
//! maps each path to the digest consented to.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::diff::{header, sections};

/// The bytes of the SHA-256 a digest keeps: 128 bits, so no two diffs
/// an author can make share one.
const KEPT: usize = 16;

/// The digest of each file's diff in `diff`, under each name its header
/// gives. It covers every line of the file's section, context included,
/// so a changed line moved elsewhere in the file changes it; a hunk's
/// place and the blob names of a text file do not, so a merge of main
/// that leaves the hunks as they were keeps it.
#[must_use]
pub fn digests(diff: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (_, section) in sections(diff) {
        let Some((a, b)) = section.lines().next().and_then(header) else {
            continue;
        };
        let binary = section
            .lines()
            .any(|l| l.starts_with("Binary files ") || l == "GIT binary patch");
        let mut hash = Sha256::new();
        for line in section.lines().skip(1) {
            let line = match line {
                l if l.starts_with("index ") && !binary => continue,
                l if l.starts_with("@@") => "@@",
                l => l,
            };
            hash.update(line.as_bytes());
            hash.update(b"\n");
        }
        let digest: String = hash
            .finalize()
            .iter()
            .take(KEPT)
            .map(|byte| format!("{byte:02x}"))
            .collect();
        out.insert(a, digest.clone());
        out.insert(b, digest);
    }

    out
}

/// What the stakeholder consented to: each path with every digest of its
/// diff a comment named.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Consent {
    files: BTreeMap<String, BTreeSet<String>>,
}

impl Consent {
    /// The consent to every file of `diff` as it is.
    #[must_use]
    pub fn to(diff: &str) -> Self {
        let mut consent = Self::default();
        for (path, digest) in digests(diff) {
            consent.add(path, digest);
        }

        consent
    }

    fn add(&mut self, path: String, digest: String) {
        self.files.entry(path).or_default().insert(digest);
    }

    /// Whether the diff of `path`, whose digest `now` holds, is one
    /// consented to.
    #[must_use]
    pub fn covers(&self, path: &str, now: &BTreeMap<String, String>) -> bool {
        now.get(path)
            .is_some_and(|digest| self.files.get(path).is_some_and(|d| d.contains(digest)))
    }
}

/// The consent in `json`, the comments the workflow kept.
///
/// # Errors
///
/// Fails when `json` is not an array of objects with a string `author`
/// and `at` and an object of string digests `files`.
pub fn read(json: &str) -> Result<Consent, String> {
    let value: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let comments = value.as_array().ok_or("not an array of comments")?;
    let mut consent = Consent::default();
    for comment in comments {
        for name in ["author", "at"] {
            comment
                .get(name)
                .and_then(Value::as_str)
                .ok_or_else(|| format!("a comment without a string {name:?}"))?;
        }
        let files = comment
            .get("files")
            .and_then(Value::as_object)
            .ok_or("a comment without an object \"files\"")?;
        for (path, digest) in files {
            let digest = digest
                .as_str()
                .ok_or_else(|| format!("a digest of {path:?} that is no string"))?;
            consent.add(path.clone(), digest.to_owned());
        }
    }

    Ok(consent)
}

#[cfg(test)]
mod tests;
