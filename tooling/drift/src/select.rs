//! Which cases a pull request's run injects (ENG-27): those whose
//! injected file it changes, those whose own test, step, scenario or
//! script file it changes, and those a changed case file holds. A
//! change that weakens a check through any other file is caught by the
//! push to main, which injects every case.

mod sources;
mod steps;

use std::fmt;
use std::io;
use std::path::Path;

use crate::{Case, Check};
use sources::Sources;

/// Changed paths under these select every case, case files aside.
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

/// What selecting cases can fail with.
#[derive(Debug)]
pub enum SelectError {
    /// A source file could not be read.
    Io { file: String, source: io::Error },
    /// The changed paths could not be named.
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
/// `root` select, in their order. A global path selects every case. A
/// case whose check's source is not found is selected by any change.
///
/// # Errors
///
/// Fails when a features, step or test file cannot be read, so a case
/// is never left out for want of an answer.
pub fn affected(root: &Path, cases: Vec<Case>, paths: &[String]) -> Result<Vec<Case>, SelectError> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    if paths.iter().any(|p| is_global(p)) {
        return Ok(cases);
    }
    let sources = Sources::read(root)?;
    let mut selected = Vec::new();
    for case in cases {
        let named = [case.injection.file, case.injection.edited(), case.case_file];
        let hit = |own: &[String]| {
            paths
                .iter()
                .any(|p| named.contains(&p.as_str()) || own.contains(p))
        };
        if sources.of(&case.check)?.is_none_or(|own| hit(&own)) {
            selected.push(case);
        }
    }
    Ok(selected)
}

fn is_case_file(path: &str) -> bool {
    path == "tooling/drift/src/cases.rs" || path.starts_with("tooling/drift/src/cases/")
}

fn is_global(path: &str) -> bool {
    GLOBAL_FILES.contains(&path)
        || (!is_case_file(path) && GLOBAL_DIRS.iter().any(|d| path.starts_with(d)))
}

/// The argument of `check` after `flag`.
fn after<'a>(check: &'a Check, flag: &str) -> Option<&'a str> {
    let mut args = check.args.iter().skip_while(|a| *a != flag);
    args.nth(1).map(String::as_str)
}

#[cfg(test)]
mod tests;
