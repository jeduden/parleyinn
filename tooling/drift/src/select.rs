//! Which cases a change can affect (ENG-27). On a pull request CI
//! injects only these, by each case's read list; a push to main injects
//! every case, which also catches what a list misses.

mod manifests;
mod reads;

use std::fmt;
use std::io;
use std::path::Path;

use crate::{Case, Check};
use reads::EVERYTHING;
pub use reads::{Tree, entry_matches};

/// Changed paths under these select every case.
const GLOBAL_DIRS: [&str; 3] = ["tooling/drift/", ".cargo/", ".github/actions/"];

/// Changing one of these selects every case.
const GLOBAL_FILES: [&str; 9] = [
    "Cargo.toml",
    "Cargo.lock",
    "clippy.toml",
    "rust-toolchain.toml",
    "mise.toml",
    "mise.lock",
    "scripts/ci-gate.sh",
    "scripts/ci-gates.txt",
    ".github/workflows/ci.yml",
];

/// The package whose tests are the scenarios.
pub(super) const SCENARIOS: &str = "scenario";

/// The package of the core the scenarios start, which their package
/// does not depend on in its manifest.
const CORE: &str = "parinn";

/// What selecting cases can fail with.
#[derive(Debug)]
pub enum SelectError {
    /// A manifest or a features file could not be read.
    Io { file: String, source: io::Error },
    /// A manifest line or a package could not be resolved.
    Unresolved(String),
}

impl fmt::Display for SelectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { file, source } => write!(f, "drift: {file}: {source}"),
            Self::Unresolved(what) => write!(f, "drift: {what}"),
        }
    }
}

impl std::error::Error for SelectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Unresolved(_) => None,
        }
    }
}

/// The cases of `cases` that the changed `paths` of the checkout at
/// `root` can affect, in their order: those whose read list holds a
/// changed path. A global path, or one no list holds, selects every
/// case.
///
/// # Errors
///
/// Fails when a manifest, a package a case checks or a features file
/// cannot be read or resolved, so a case is never left out for want of
/// an answer.
pub fn affected(root: &Path, cases: Vec<Case>, paths: &[String]) -> Result<Vec<Case>, SelectError> {
    if paths.iter().any(|p| is_global(p)) {
        return Ok(cases);
    }
    let tree = Tree::read(root, paths)?;
    let lists = cases
        .iter()
        .map(|c| tree.reads(c))
        .collect::<Result<Vec<_>, _>>()?;
    let holds = |list: &[String], path: &str| list.iter().any(|e| entry_matches(e, path));
    let known = |path: &String| {
        lists.iter().any(|list| {
            list.iter()
                .any(|e| e != EVERYTHING && entry_matches(e, path))
        })
    };
    if !paths.iter().all(known) {
        return Ok(cases);
    }
    Ok(cases
        .into_iter()
        .zip(&lists)
        .filter(|(_, list)| paths.iter().any(|p| holds(list, p)))
        .map(|(c, _)| c)
        .collect())
}

fn is_global(path: &str) -> bool {
    GLOBAL_FILES.contains(&path) || GLOBAL_DIRS.iter().any(|d| path.starts_with(d))
}

/// The tags on the tag lines of a features file.
fn tags(body: &str) -> impl Iterator<Item = String> {
    body.lines()
        .map(str::trim)
        .filter(|l| l.starts_with('@'))
        .flat_map(str::split_whitespace)
        .map(str::to_owned)
}

/// The tag a scenario check runs.
fn scenario_tag(check: &Check) -> Option<&str> {
    check
        .args
        .iter()
        .skip_while(|a| *a != "--tags")
        .nth(1)
        .map(String::as_str)
}

#[cfg(test)]
mod tests;
