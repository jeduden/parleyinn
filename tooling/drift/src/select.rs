//! Which cases a change can affect (ENG-27). On a pull request CI
//! injects only these; a push to main injects every case, which also
//! catches a change to data a check reads that no rule here follows.

mod manifests;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use crate::{Case, Check};
use manifests::Workspace;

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
const SCENARIOS: &str = "scenario";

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

/// What a change holds, as far as selection asks.
struct Change<'a> {
    paths: &'a [String],
    /// The tags of the changed features files.
    tags: BTreeSet<String>,
    /// Whether a changed features file no longer exists.
    feature_gone: bool,
}

impl Change<'_> {
    fn holds(&self, path: &str) -> bool {
        self.paths.iter().any(|p| p == path)
    }

    fn any(&self, matches: impl Fn(&str) -> bool) -> bool {
        self.paths.iter().any(|p| matches(p))
    }
}

/// The cases of `cases` that the changed `paths` of the checkout at
/// `root` can affect, in their order.
///
/// # Errors
///
/// Fails when a manifest, a package a case checks or a changed
/// features file cannot be read or resolved, so a case is never left
/// out for want of an answer.
pub fn affected(root: &Path, cases: Vec<Case>, paths: &[String]) -> Result<Vec<Case>, SelectError> {
    if paths.iter().any(|p| is_global(p)) {
        return Ok(cases);
    }
    let change = read_change(root, paths)?;
    let workspace = Workspace::read(root)?;
    let mut dirs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut held = Vec::new();
    for case in cases {
        let checked = check_affected(&case.check, &change, &workspace, &mut dirs)?;
        let injected = change.holds(case.injection.file) || change.holds(case.injection.edited());
        if checked || injected {
            held.push(case);
        }
    }
    Ok(held)
}

fn is_global(path: &str) -> bool {
    GLOBAL_FILES.contains(&path) || GLOBAL_DIRS.iter().any(|d| path.starts_with(d))
}

fn read_change<'a>(root: &Path, paths: &'a [String]) -> Result<Change<'a>, SelectError> {
    let mut change = Change {
        paths,
        tags: BTreeSet::new(),
        feature_gone: false,
    };
    for path in paths.iter().filter(|p| p.starts_with("features/")) {
        match fs::read_to_string(root.join(path)) {
            Ok(body) => change.tags.extend(tags(&body)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => change.feature_gone = true,
            Err(source) => {
                return Err(SelectError::Io {
                    file: path.clone(),
                    source,
                });
            }
        }
    }
    Ok(change)
}

/// The tags on the tag lines of a features file.
fn tags(body: &str) -> impl Iterator<Item = String> {
    body.lines()
        .map(str::trim)
        .filter(|l| l.starts_with('@'))
        .flat_map(str::split_whitespace)
        .map(str::to_owned)
}

/// Whether `change` can change what `check` answers; a check of a tool
/// this does not know is taken to be affected.
fn check_affected(
    check: &Check,
    change: &Change<'_>,
    workspace: &Workspace,
    dirs: &mut BTreeMap<String, Vec<String>>,
) -> Result<bool, SelectError> {
    Ok(match check.tool.as_str() {
        "cargo" => cargo_affected(check, change, workspace, dirs)?,
        "mdsmith" => {
            change.any(|p| p == ".mdsmith.yml" || p.rsplit('/').next() == Some("proto.md"))
        }
        "taplo" => change
            .any(|p| p == ".taplo.toml" || p.starts_with(".taplo/") || p.ends_with(".schema.json")),
        "sh" => check
            .args
            .first()
            .is_some_and(|script| change.holds(script)),
        _ => true,
    })
}

/// Whether `change` reaches a crate `check`'s package is built from,
/// or, for a scenario, its features file.
fn cargo_affected(
    check: &Check,
    change: &Change<'_>,
    workspace: &Workspace,
    dirs: &mut BTreeMap<String, Vec<String>>,
) -> Result<bool, SelectError> {
    let package = check
        .args
        .iter()
        .skip_while(|a| *a != "-p")
        .nth(1)
        .ok_or_else(|| SelectError::Unresolved(format!("{check} names no package")))?;
    if !dirs.contains_key(package) {
        let mut built = workspace.dirs(package)?;
        if package == SCENARIOS {
            built.extend(workspace.dirs(CORE)?);
        }
        dirs.insert(package.clone(), built);
    }
    let built = dirs.get(package).map(Vec::as_slice).unwrap_or_default();
    if change.any(|p| built.iter().any(|d| p.starts_with(d.as_str()))) {
        return Ok(true);
    }
    Ok(scenario_tag(check).is_some_and(|tag| change.feature_gone || change.tags.contains(tag)))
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
