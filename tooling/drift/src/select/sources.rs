//! The files that hold a check's own test, steps, scenario or script.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use super::steps::{Pattern, patterns, scenario_steps};
use super::{SelectError, after};
use crate::Check;

/// The directory of the scenarios' step definitions.
const STEPS: &str = "tooling/scenario/tests/bdd";

/// The scenarios and step definitions of the checkout.
pub(super) struct Sources<'a> {
    root: &'a Path,
    /// Each features file with its tags' steps.
    features: Vec<(String, BTreeMap<String, Vec<String>>)>,
    /// Each step file with its definitions.
    steps: Vec<(String, Vec<Pattern>)>,
}

impl<'a> Sources<'a> {
    pub(super) fn read(root: &'a Path) -> Result<Self, SelectError> {
        let mut features = Vec::new();
        for (file, body) in files(root, "features", ".feature")? {
            features.push((file, scenario_steps(&body)));
        }
        let steps = files(root, STEPS, ".rs")?
            .into_iter()
            .map(|(file, body)| (file, patterns(&body)))
            .collect();
        Ok(Self {
            root,
            features,
            steps,
        })
    }

    /// The files holding the source of `check`, none for a linter or
    /// for clippy, which have no test of their own. `None` when the
    /// source is not found.
    pub(super) fn of(&self, check: &Check) -> Result<Option<Vec<String>>, SelectError> {
        Ok(match check.tool.as_str() {
            "mdsmith" | "taplo" => Some(Vec::new()),
            "sh" => check.args.first().map(|script| vec![script.clone()]),
            "cargo" => match (
                check.args.first().map(String::as_str),
                after(check, "--tags"),
            ) {
                (Some("clippy"), _) => Some(Vec::new()),
                (_, Some(tag)) => self.scenario(tag),
                _ => self.test(check)?,
            },
            _ => None,
        })
    }

    /// The features files that hold `tag` and the step files its steps
    /// match.
    fn scenario(&self, tag: &str) -> Option<Vec<String>> {
        let mut own = BTreeSet::new();
        for (file, tags) in &self.features {
            let Some(steps) = tags.get(tag) else {
                continue;
            };
            own.insert(file.clone());
            for step in steps {
                let mut found = self
                    .steps
                    .iter()
                    .filter(|(_, defined)| defined.iter().any(|p| p.matches(step)))
                    .peekable();
                found.peek()?;
                own.extend(found.map(|(file, _)| file.clone()));
            }
        }
        (!own.is_empty()).then(|| own.into_iter().collect())
    }

    /// The files of the package's tests that define the test `check`
    /// names.
    fn test(&self, check: &Check) -> Result<Option<Vec<String>>, SelectError> {
        let (Some(package), Some(name)) = (after(check, "-p"), after(check, "--exact")) else {
            return Ok(None);
        };
        let kind = if check.args.iter().any(|a| a == "--lib") {
            "src"
        } else {
            "tests"
        };
        let defined = format!("fn {}(", name.rsplit("::").next().unwrap_or(name));
        let mut own = Vec::new();
        for dir in ["crates", "tooling"] {
            let dir = format!("{dir}/{package}/{kind}");
            let found = files(self.root, &dir, ".rs")?;
            own.extend(
                found
                    .into_iter()
                    .filter(|(_, body)| body.contains(&defined))
                    .map(|(file, _)| file),
            );
        }
        Ok((!own.is_empty()).then_some(own))
    }
}

/// Each file under `dir` of `root` whose name ends in `end`, with its
/// text. A directory that does not exist holds none.
fn files(root: &Path, dir: &str, end: &str) -> Result<Vec<(String, String)>, SelectError> {
    let failed = |file: &str, source| SelectError::Io {
        file: file.to_owned(),
        source,
    };
    let entries = match fs::read_dir(root.join(dir)) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(failed(dir, e)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| failed(dir, e))?;
        let file = format!("{dir}/{}", entry.file_name().to_string_lossy());
        if file.ends_with(end) {
            let body = fs::read_to_string(entry.path()).map_err(|e| failed(&file, e))?;
            found.push((file, body));
        } else if entry.path().is_dir() {
            found.extend(files(root, &file, end)?);
        }
    }
    found.sort();
    Ok(found)
}
