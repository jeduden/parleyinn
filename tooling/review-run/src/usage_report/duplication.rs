//! What a review hands its agents twice: the requirement ids more than
//! one specialist's context file quotes, with the bytes of the lines
//! that quote them past the first file, and the bundle written to each
//! generalist.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::RunUse;
use super::gather::BUNDLE;

/// Where the specialists' context files are, under the work directory.
const CONTEXT: &str = "review/context";
/// The most ids the report lists.
const TOP: usize = 15;

/// One id quoted in more than one context file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Repeated {
    pub id: String,
    /// How many context files quote it.
    pub files: usize,
    /// The bytes of the lines quoting it in every file but the first.
    pub bytes: u64,
}

/// The bundle one generalist was handed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BundleUse {
    pub agent: String,
    pub bytes: u64,
    /// Whether its log shows it read the bundle.
    pub read: bool,
}

/// The duplication within the review.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Duplication {
    pub context_files: usize,
    pub context_bytes: u64,
    /// Ids quoted in at least one context file.
    pub ids_quoted: usize,
    /// Ids quoted in more than one.
    pub ids_repeated: usize,
    /// Quotes past each id's first file, added.
    pub repeats: usize,
    /// Their bytes, added.
    pub repeat_bytes: u64,
    /// The dearest repeated ids, by bytes.
    pub top: Vec<Repeated>,
    pub bundle_bytes: u64,
    pub bundle_to: Vec<BundleUse>,
}

/// Whether `token` is a requirement id: two to six capitals, a hyphen
/// and two to four digits, as `PIN-02` and `ENG-28`.
#[must_use]
pub fn is_id(token: &str) -> bool {
    let Some((family, number)) = token.split_once('-') else {
        return false;
    };
    (2..=6).contains(&family.len())
        && family.bytes().all(|b| b.is_ascii_uppercase())
        && (2..=4).contains(&number.len())
        && number.bytes().all(|b| b.is_ascii_digit())
}

/// The ids a line quotes.
fn ids_of(line: &str) -> BTreeSet<&str> {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|t| is_id(t))
        .collect()
}

/// For each id, each file quoting it, by name, and the bytes of its
/// lines there.
type Quotes = BTreeMap<String, BTreeMap<String, u64>>;

/// Adds one file's lines to `quotes`.
fn quote(quotes: &mut Quotes, file: &str, text: &str) {
    for line in text.lines() {
        for id in ids_of(line) {
            let bytes = quotes
                .entry(id.to_owned())
                .or_default()
                .entry(file.to_owned())
                .or_default();
            *bytes += u64::try_from(line.len() + 1).unwrap_or(u64::MAX);
        }
    }
}

/// Reads every context file; a file that does not read is a note.
fn contexts(workdir: &Path, notes: &mut Vec<String>) -> (Quotes, usize, u64) {
    let dir = workdir.join(CONTEXT);
    let mut names: Vec<String> = match fs::read_dir(&dir) {
        Ok(entries) => super::names(entries.map(|e| e.map(|e| e.file_name())), CONTEXT, notes),
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            notes.push(format!("read {CONTEXT}: {e}"));
            Vec::new()
        }
    };
    names.retain(|n| n.ends_with(".md"));
    names.sort();
    let mut quotes = Quotes::new();
    let (mut files, mut bytes) = (0, 0);
    for name in names {
        match fs::read(dir.join(&name)) {
            Ok(raw) => {
                files += 1;
                bytes += u64::try_from(raw.len()).unwrap_or(u64::MAX);
                quote(&mut quotes, &name, &String::from_utf8_lossy(&raw));
            }
            Err(e) => notes.push(format!("read {CONTEXT}/{name}: {e}")),
        }
    }

    (quotes, files, bytes)
}

/// The bundle each generalist's last run was handed: its final run, or
/// else its second attempt; a first attempt a later one replaced is not
/// the last.
fn bundles(runs: &[RunUse]) -> Vec<BundleUse> {
    let rank = |attempt: &str| u8::from(attempt == "final");
    let mut last: Vec<(u8, BundleUse)> = runs
        .iter()
        .filter(|r| r.tier == "generalist" && r.attempt != "first")
        .map(|r| {
            let read = r
                .files
                .iter()
                .any(|f| f.tool == "read" && f.path.ends_with(BUNDLE));
            let bundle = BundleUse {
                agent: r.agent.clone(),
                bytes: r.handed.bundle_bytes,
                read,
            };
            (rank(&r.attempt), bundle)
        })
        .collect();
    last.sort_by(|a, b| a.1.agent.cmp(&b.1.agent).then_with(|| b.0.cmp(&a.0)));
    last.dedup_by(|a, b| a.1.agent == b.1.agent);

    last.into_iter().map(|(_, b)| b).collect()
}

/// The review's duplication, from the context files under `workdir` and
/// the runs' handed bundles.
#[must_use]
pub fn measure(workdir: &Path, runs: &[RunUse], notes: &mut Vec<String>) -> Duplication {
    let (quotes, context_files, context_bytes) = contexts(workdir, notes);
    let mut repeated: Vec<Repeated> = quotes
        .iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|(id, files)| Repeated {
            id: id.clone(),
            files: files.len(),
            bytes: files.values().skip(1).sum(),
        })
        .collect();
    repeated.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.id.cmp(&b.id)));
    let bundle_to = bundles(runs);
    Duplication {
        context_files,
        context_bytes,
        ids_quoted: quotes.len(),
        ids_repeated: repeated.len(),
        repeats: repeated.iter().map(|r| r.files - 1).sum(),
        repeat_bytes: repeated.iter().map(|r| r.bytes).sum(),
        top: repeated.into_iter().take(TOP).collect(),
        bundle_bytes: bundle_to.iter().map(|b| b.bytes).max().unwrap_or_default(),
        bundle_to,
    }
}

#[cfg(test)]
mod tests;
