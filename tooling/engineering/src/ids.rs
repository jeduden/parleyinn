//! The id gate: every requirement and ADR id the Markdown names
//! resolves to a definition. `plan/` and `research/` hold history and
//! proposals, which name ids that were dropped or not yet written, and
//! are not read.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The ids named on purpose with no definition, one per line with the
/// reason, `#` starting a comment. It only shrinks.
pub const KNOWN: &str = "tooling/engineering/unresolved-ids.txt";

/// The directories no Markdown is read from, at any depth.
const SKIPPED: [&str; 5] = [".git", "node_modules", "plan", "research", "target"];

/// What reading the repository can fail with.
#[derive(Debug)]
pub enum Error {
    /// A directory could not be listed, or a file read.
    Read { path: PathBuf, source: io::Error },
    /// The specification could not be read.
    Srs(srs::Error),
    /// The decision records could not be read.
    Adr(adr::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => write!(f, "read {}: {source}", path.display()),
            Self::Srs(err) => err.fmt(f),
            Self::Adr(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Srs(err) => Some(err),
            Self::Adr(err) => Some(err),
        }
    }
}

/// The requirement and ADR ids `line` names, in order: a family prefix
/// and two digits, or `ADR-` and digits, standing on its own. A file
/// name's slug may follow the digits.
#[must_use]
pub fn named(line: &str) -> Vec<&str> {
    let bytes = line.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = Vec::new();
    for (dash, _) in line.match_indices('-') {
        let start = bytes[..dash]
            .iter()
            .rposition(|b| !b.is_ascii_uppercase())
            .map_or(0, |i| i + 1);
        let prefix = &line[start..dash];
        let digits = bytes[dash + 1..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let end = dash + 1 + digits;
        let known = if prefix == "ADR" {
            digits > 0
        } else {
            digits == 2 && srs::FAMILIES.contains(&prefix)
        };
        let alone = (start == 0 || !(word(bytes[start - 1]) || bytes[start - 1] == b'-'))
            && bytes.get(end).is_none_or(|&b| !word(b));
        if known && alone {
            out.push(&line[start..end]);
        }
    }

    out
}

/// Every id the Markdown of the repository at `root` names that neither
/// resolves nor stands on [`KNOWN`], and every entry of that list that
/// no longer belongs there, sorted, one line each.
///
/// # Errors
///
/// Fails when the repository cannot be read.
pub fn unresolved(root: &Path) -> Result<Vec<String>, Error> {
    let defined = defined(root)?;
    let known = known(root)?;
    let mut seen = BTreeSet::new();
    let mut problems = Vec::new();
    for path in markdown_under(root)? {
        let body = read(&path)?;
        let file = relative(root, &path);
        for (n, line) in (1..).zip(body.lines()) {
            for id in named(line) {
                seen.insert(id.to_owned());
                if !defined.contains(id) && !known.contains_key(id) {
                    problems.push(format!(
                        "{file}:{n}: {id} does not resolve: no requirement or ADR has that id"
                    ));
                }
            }
        }
    }
    for id in known.keys() {
        if defined.contains(id) {
            problems.push(format!(
                "{KNOWN}: {id} resolves now; remove it from the list"
            ));
        } else if !seen.contains(id) {
            problems.push(format!(
                "{KNOWN}: {id} is named nowhere; remove it from the list"
            ));
        }
    }
    problems.sort();
    problems.dedup();

    Ok(problems)
}

/// The ids that have a definition: each requirement, each ADR file, and
/// each decision the SRS still writes as a `**ADR-NN**:` bullet.
fn defined(root: &Path) -> Result<BTreeSet<String>, Error> {
    let srs_dir = root.join("docs/srs");
    let mut out: BTreeSet<String> = srs::load(&srs_dir)
        .map_err(Error::Srs)?
        .into_iter()
        .map(|r| r.id)
        .collect();
    let adrs = adr::load(&root.join("docs/adr")).map_err(Error::Adr)?;
    out.extend(adrs.into_iter().map(|a| a.id));
    for path in markdown_under(&srs_dir)? {
        out.extend(read(&path)?.lines().filter_map(|line| {
            let (id, _) = line.strip_prefix("- **")?.split_once("**:")?;
            id.starts_with("ADR-").then(|| id.to_owned())
        }));
    }

    Ok(out)
}

/// The entries of [`KNOWN`], each id to its reason; none when the file
/// is absent.
fn known(root: &Path) -> Result<BTreeMap<String, String>, Error> {
    let path = root.join(KNOWN);
    if !path.exists() {
        return Ok(BTreeMap::new());
    }

    Ok(read(&path)?
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (id, reason) = line.split_once(' ').unwrap_or((line, ""));
            (id.to_owned(), reason.to_owned())
        })
        .collect())
}

/// Every `.md` file under `dir`, sorted, past the [`SKIPPED`]
/// directories.
pub(crate) fn markdown_under(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    let walk = |source| Error::Read {
        path: dir.to_path_buf(),
        source,
    };
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(walk)? {
        let entry = entry.map_err(walk)?;
        let path = entry.path();
        if entry.file_type().map_err(walk)?.is_dir() {
            if !SKIPPED.iter().any(|s| entry.file_name() == *s) {
                out.extend(markdown_under(&path)?);
            }
        } else if path.extension().is_some_and(|e| e == "md") {
            out.push(path);
        }
    }
    out.sort();

    Ok(out)
}

/// The text of the file at `path`.
pub(crate) fn read(path: &Path) -> Result<String, Error> {
    fs::read_to_string(path).map_err(|source| Error::Read {
        path: path.to_path_buf(),
        source,
    })
}

/// `path` under `root`, written with forward slashes.
pub(crate) fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests;
