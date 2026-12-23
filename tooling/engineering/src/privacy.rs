//! ENG-22: every privacy or data-flow statement in the documentation
//! cites the test that proves it. A statement is a paragraph, list item
//! or table row that says what is sent, kept or reachable, or that
//! nothing is: it holds one of [`PHRASES`]. It cites a test after `test:` or
//! `tests:`, in backticks: the name of a test function that exists and
//! is not ignored, or the `@ID` of a scenario that is not pending. A
//! test in the workspace passes when CI is green, which the CI gates
//! hold; a cited name that does not exist fails here.

use std::fs;
use std::path::Path;

use crate::Checkout;

/// The phrases that make a block a privacy or data-flow statement, in
/// lower case. A claim worded without one is not found here: it is the
/// review's to catch, and its wording joins this list.
pub const PHRASES: [&str; 20] = [
    "telemetry",
    "opens no socket",
    "no outbound",
    "no network",
    "off the machine",
    "never leaves",
    "sends no",
    "leaves the machine",
    "on your machines",
    "central service",
    "keys stay",
    "carry no",
    "no model credential",
    "oauth token",
    "claude token",
    "stages the token",
    "network use",
    "network denied",
    "denies the network",
    "network call",
];

/// The documentation the statements are read in: these files and the
/// Markdown files directly in these directories. The specification, the
/// domain model and the decision records say what is required or was
/// decided, not what ships, so they are not read, nor is a block they
/// generate.
const FILES: [&str; 4] = [
    "README.md",
    "SECURITY.md",
    "CHANGELOG.md",
    "DEPENDENCIES.md",
];
/// The file of [`FILES`] a checkout must hold (ENG-24).
const REQUIRED: &str = "SECURITY.md";
const DIRECTORIES: [&str; 6] = [
    "docs",
    "docs/actions",
    "docs/changelog",
    "docs/security",
    "docs/testing",
    "docs/agents",
];

/// One statement and the tests it cites.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    pub file: String,
    pub line: usize,
    pub cites: Vec<String>,
}

/// The tests a block of prose or one table row cites: after `test:` or
/// `tests:`, backtick spans joined by commas or `and`; each is a test
/// function's name or a scenario's `@ID`.
#[must_use]
pub fn cites(block: &str) -> Vec<String> {
    let mut out = Vec::new();
    let flat = block.replace('\n', " ");
    let mut rest = flat.as_str();
    while let Some(at) = ["test: ", "tests: "]
        .iter()
        .filter_map(|m| rest.find(m))
        .min()
    {
        let (_, after) = rest.split_at(at);
        let mut text = after.split_once(": ").map_or("", |(_, t)| t.trim_start());
        while let Some(span) = text.strip_prefix('`').and_then(|t| t.split_once('`')) {
            out.push(span.0.to_owned());
            text = span.1;
            let joined = [", and ", ", ", " and "]
                .iter()
                .find_map(|j| text.strip_prefix(j));
            match joined {
                Some(t) => text = t.trim_start(),
                None => break,
            }
        }
        rest = text;
    }

    out
}

/// Whether `line` starts a list item.
pub(crate) fn list_item(line: &str) -> bool {
    let line = line.trim_start();
    let numbered = line.trim_start_matches(|c: char| c.is_ascii_digit());

    line.starts_with("- ")
        || line.starts_with("* ")
        || (numbered.len() < line.len() && numbered.starts_with(". "))
}

/// Where a generated block's text may come from and not be read here:
/// the specification and the plans, which say what is required or
/// proposed.
const UNREAD_SOURCES: [&str; 3] = ["docs/srs/", "../srs/", "\"plan/"];

/// The lines of `body` with those of a block generated from
/// [`UNREAD_SOURCES`] blanked.
fn written_here(body: &str) -> Vec<&str> {
    let mut generated = false;
    let mut unread = false;
    body.lines()
        .map(|line| {
            if line.starts_with("<?include") || line.starts_with("<?catalog") {
                generated = true;
            } else if line.starts_with("<?/") {
                generated = false;
                unread = false;
            } else if generated {
                unread |= UNREAD_SOURCES.iter().any(|s| line.contains(s));
            }
            if unread { "" } else { line }
        })
        .collect()
}

/// The statements of `body`, a file named `file`, code fences left out.
/// A table row and a list item are each a block of their own; elsewhere a
/// block runs to the next blank line, so a citation may sit on a later
/// line of the paragraph or item.
#[must_use]
pub fn statements(file: &str, body: &str) -> Vec<Statement> {
    let mut fenced = false;
    let mut blocks: Vec<(usize, String)> = Vec::new();
    let mut open = false;
    for (i, line) in written_here(body).into_iter().enumerate() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            open = false;
            continue;
        }
        if fenced {
            continue;
        }
        let table = line.trim_start().starts_with('|');
        if line.trim().is_empty() {
            open = false;
        } else if open && !table && !list_item(line) {
            if let Some((_, text)) = blocks.last_mut() {
                text.push('\n');
                text.push_str(line);
            }
        } else {
            blocks.push((i + 1, line.to_owned()));
            open = !table;
        }
    }

    blocks
        .into_iter()
        .filter(|(_, text)| {
            let lower = text.to_lowercase();
            PHRASES.iter().any(|p| lower.contains(p))
        })
        .map(|(line, text)| Statement {
            file: file.to_owned(),
            line,
            cites: cites(&text),
        })
        .collect()
}

/// Every test function in the workspace's Rust files, by name, with
/// whether it runs: `#[test]` before it and no `#[ignore]`.
///
/// # Errors
///
/// Fails when a directory cannot be listed or a file read.
pub fn test_functions(c: &Checkout) -> Result<Vec<(String, bool)>, String> {
    let mut files = Vec::new();
    for dir in ["crates", "tooling"] {
        rust_files(&c.root.join(dir), &mut files)?;
    }
    let mut out = Vec::new();
    for path in files {
        let body =
            fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let lines: Vec<&str> = body.lines().collect();
        for (at, line) in lines.iter().enumerate() {
            let Some(name) = line
                .trim_start()
                .strip_prefix("fn ")
                .and_then(|r| r.split_once('(').map(|(n, _)| n))
            else {
                continue;
            };
            let before = &lines[at.saturating_sub(3)..at];
            if before.iter().any(|l| l.contains("#[test]")) {
                let ignored = before.iter().any(|l| l.contains("#[ignore"));
                out.push((name.to_owned(), !ignored));
            }
        }
    }

    Ok(out)
}

/// Collects the `.rs` files under `dir`.
fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
    let list = |e: std::io::Error| format!("list {}: {e}", dir.display());
    for entry in fs::read_dir(dir).map_err(list)? {
        let path = entry.map_err(list)?.path();
        if path.is_dir() {
            rust_files(&path, out)?;
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }

    Ok(())
}

/// Whether `cite` names a test that exists and runs, or a scenario that
/// is not pending.
#[must_use]
pub fn resolves(tests: &[(String, bool)], scenarios: &[(String, bool)], cite: &str) -> bool {
    match cite.strip_prefix('@') {
        Some(id) => scenarios.iter().any(|(s, pending)| s == id && !pending),
        None => tests.iter().any(|(name, runs)| name == cite && *runs),
    }
}

/// The Markdown files the statements are read in.
fn documentation(c: &Checkout) -> Vec<String> {
    let mut found: Vec<String> = FILES
        .iter()
        .filter(|f| **f == REQUIRED || c.root.join(f).is_file())
        .map(|f| (*f).to_owned())
        .collect();
    for dir in DIRECTORIES {
        let Ok(entries) = fs::read_dir(c.root.join(dir)) else {
            continue;
        };
        let mut names: Vec<String> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "md") && p.is_file())
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        names.sort();
        found.extend(names.into_iter().map(|n| format!("{dir}/{n}")));
    }

    found
}

/// Every statement in the documentation, with the file it is in.
///
/// # Errors
///
/// Fails when a documentation file cannot be read.
pub fn all(c: &Checkout) -> Result<Vec<Statement>, String> {
    let mut out = Vec::new();
    for file in documentation(c) {
        out.extend(statements(&file, &c.read(&file)?));
    }

    Ok(out)
}

/// What the check finds of the statements, by kind: each that cites no
/// test, and each citation that resolves to no test that exists and
/// runs, with its statement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Findings {
    pub uncited: Vec<Statement>,
    pub unresolved: Vec<(Statement, String)>,
}

/// Sorts `statements` into [`Findings`], given the workspace's test
/// functions and the scenarios' pending states.
#[must_use]
pub fn findings(
    statements: &[Statement],
    tests: &[(String, bool)],
    scenarios: &[(String, bool)],
) -> Findings {
    let mut found = Findings::default();
    for s in statements {
        if s.cites.is_empty() {
            found.uncited.push(s.clone());
        }
        for cite in &s.cites {
            if !resolves(tests, scenarios, cite) {
                found.unresolved.push((s.clone(), cite.clone()));
            }
        }
    }

    found
}

/// The [`Findings`] of the checkout's documentation.
///
/// # Errors
///
/// Fails when a documentation or Rust file cannot be read.
pub fn checked(c: &Checkout, scenarios: &[(String, bool)]) -> Result<Findings, String> {
    Ok(findings(&all(c)?, &test_functions(c)?, scenarios))
}

impl Findings {
    /// One problem line per finding, uncited statements first.
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let uncited = self
            .uncited
            .iter()
            .map(|s| format!("{}:{}: a privacy statement cites no test", s.file, s.line));
        let unresolved = self.unresolved.iter().map(|(s, cite)| {
            format!(
                "{}:{}: cites {cite}, which is no test that exists and runs",
                s.file, s.line
            )
        });

        uncited.chain(unresolved).collect()
    }
}

/// Requires each statement to cite at least one test, and every test it
/// cites to exist.
#[must_use]
pub fn proven(c: &Checkout, scenarios: &[(String, bool)]) -> Vec<String> {
    match checked(c, scenarios) {
        Ok(found) => found.problems(),
        Err(e) => vec![e],
    }
}

/// The scenarios of the checkout, each by id and whether it is pending.
///
/// # Errors
///
/// Fails when the features cannot be read.
pub fn scenario_states(features: &Path) -> Result<Vec<(String, bool)>, String> {
    scenario::scenarios(features)
        .map(|all| all.into_iter().map(|s| (s.id, s.pending)).collect())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
