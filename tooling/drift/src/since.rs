//! The base a pull request's run selects against: what `git` says
//! changed since a revision (ENG-27). A failure is an error, never an
//! empty change.

use std::path::Path;
use std::process::Command;

use crate::{Case, SelectError, affected};

/// The cases of `cases` a run of the checkout at `root` injects: every
/// case when `since` is unset or empty, else those the change between
/// that revision and `HEAD` can affect.
///
/// # Errors
///
/// Fails when `git` cannot name the changed paths, or as [`affected`]
/// does.
pub fn select_since(
    root: &Path,
    cases: Vec<Case>,
    since: Option<&str>,
) -> Result<Vec<Case>, SelectError> {
    match since.filter(|s| !s.is_empty()) {
        None => Ok(cases),
        Some(base) => affected(root, cases, &changed("git", root, base)?),
    }
}

/// The paths that differ between `base` and `HEAD` in the checkout at
/// `root`, a rename as both of its names, as the `git` program names
/// them.
fn changed(git: &str, root: &Path, base: &str) -> Result<Vec<String>, SelectError> {
    let failed = |why: String| SelectError::Unresolved(format!("git diff {base} HEAD: {why}"));
    let out = Command::new(git)
        .arg("-C")
        .arg(root)
        .args(["diff", "--name-only", "--no-renames", "-z"])
        .args(["--end-of-options", base, "HEAD", "--"])
        .output()
        .map_err(|source| SelectError::Io {
            file: "git diff".to_owned(),
            source,
        })?;
    if !out.status.success() {
        return Err(failed(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    let names = String::from_utf8(out.stdout).map_err(|e| failed(e.to_string()))?;
    Ok(names.split_terminator('\0').map(str::to_owned).collect())
}

#[cfg(test)]
mod tests;
