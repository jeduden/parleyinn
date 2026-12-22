//! One requirement's links: its text, its scenario, the step
//! definitions its steps bind, and the ADRs and plans that name it.
//! Each is read from the sources, so nothing here is kept by hand.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};
use std::path::Path;

use scenario::{Scenario, StepDef};

use crate::ids::{self, markdown_under, named, read, relative};

/// Where the scenarios' step definitions live.
const STEP_DIR: &str = "tooling/scenario/tests/bdd";

/// What tracing an id can fail with.
#[derive(Debug)]
pub enum Error {
    /// No requirement has the id.
    Unknown(String),
    /// The specification could not be read.
    Srs(srs::Error),
    /// A file or the decision records could not be read.
    Read(ids::Error),
    /// The scenarios or their step definitions could not be read.
    Scenario(scenario::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(id) => write!(f, "no requirement has the id {id}"),
            Self::Srs(err) => err.fmt(f),
            Self::Read(err) => err.fmt(f),
            Self::Scenario(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unknown(_) => None,
            Self::Srs(err) => Some(err),
            Self::Read(err) => Some(err),
            Self::Scenario(err) => Some(err),
        }
    }
}

/// The report on the requirement `id` in the repository at `root`.
///
/// # Errors
///
/// Fails when no requirement has `id`, or a source cannot be read.
pub fn trace(root: &Path, id: &str) -> Result<String, Error> {
    let requirement = srs::load(&root.join("docs/srs"))
        .map_err(Error::Srs)?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| Error::Unknown(id.to_owned()))?;
    let mut out = format!(
        "{id}\n{}:{}\n",
        relative(root, &requirement.path),
        requirement.line
    );
    let fields = fields(&requirement);
    if !fields.is_empty() {
        let _ = writeln!(out, "{fields}");
    }
    let _ = writeln!(out, "\n{}\n", requirement.text);
    out.push_str(&scenario_of(root, id)?);
    out.push('\n');
    out.push_str(&adrs_naming(root, id)?);
    out.push_str(&plans_naming(root, id)?);

    Ok(out)
}

/// The requirement's fields on one line, those it has.
fn fields(r: &srs::Requirement) -> String {
    let traces = r.traces.join(" ");
    [
        ("Pri", &r.priority),
        ("Ver", &r.verify),
        ("Traces", &traces),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .map(|(name, value)| format!("{name} {value}"))
    .collect::<Vec<_>>()
    .join(", ")
}

/// The scenario tagged `id`, each step with the definitions it binds.
fn scenario_of(root: &Path, id: &str) -> Result<String, Error> {
    let found = scenario::scenarios(&root.join("features"))
        .map_err(Error::Scenario)?
        .into_iter()
        .find(|s| s.id == id);
    let Some(sc) = found else {
        return Ok("Scenario: none\n".to_owned());
    };
    let defs = scenario::step_definitions(&root.join(STEP_DIR)).map_err(Error::Scenario)?;
    let mut out = format!(
        "Scenario ({}): {}:{} {}\n",
        state(&sc),
        relative(root, &sc.path),
        sc.line,
        sc.name
    );
    for (kind, text) in sc.step_kinds.iter().zip(&sc.steps) {
        let _ = writeln!(out, "  {kind} {text}");
        let bound = bound(&defs, &sc, kind, text);
        if bound.is_empty() {
            out.push_str("    no step definition\n");
        }
        for key in bound {
            let _ = writeln!(out, "    {key}");
        }
    }

    Ok(out)
}

/// Whether the scenario runs: `live`, `pending`, or pending with the
/// Examples rows that run anyway.
fn state(sc: &Scenario) -> String {
    match (sc.pending, sc.running.len()) {
        (false, _) => "live".to_owned(),
        (true, 0) => "pending".to_owned(),
        (true, rows) => format!("pending, {rows} Examples rows run"),
    }
}

/// The definitions, as file and function, that bind the step `text`,
/// its placeholders filled from each Examples row.
fn bound(defs: &[StepDef], sc: &Scenario, kind: &str, text: &str) -> BTreeSet<String> {
    let mut texts: Vec<String> = sc
        .examples
        .iter()
        .map(|row| {
            row.iter().fold(text.to_owned(), |t, (head, cell)| {
                t.replace(&format!("<{head}>"), cell)
            })
        })
        .collect();
    if texts.is_empty() {
        texts.push(text.to_owned());
    }

    defs.iter()
        .filter(|d| texts.iter().any(|t| d.matches(kind, t)))
        .map(StepDef::key)
        .collect()
}

/// Whether `body` names `id`.
fn names(body: &str, id: &str) -> bool {
    body.lines().any(|line| named(line).contains(&id))
}

/// The decision records that name `id`.
fn adrs_naming(root: &Path, id: &str) -> Result<String, Error> {
    let records = adr::load(&root.join("docs/adr")).map_err(|e| Error::Read(ids::Error::Adr(e)))?;
    let mut lines = String::new();
    for a in records {
        if names(&read(&a.path).map_err(Error::Read)?, id) {
            let _ = writeln!(
                lines,
                "  {} ({}) {}\n    {}",
                a.id,
                a.status,
                a.title,
                relative(root, &a.path)
            );
        }
    }

    Ok(listed("ADRs", &lines))
}

/// The plans that name `id` in any of their files.
fn plans_naming(root: &Path, id: &str) -> Result<String, Error> {
    let plans = root.join("plan");
    let mut found = BTreeSet::new();
    for path in markdown_under(&plans).map_err(Error::Read)? {
        if names(&read(&path).map_err(Error::Read)?, id) {
            // A plan is a directory with a plan.md, or else one file.
            let main = path
                .strip_prefix(&plans)
                .ok()
                .and_then(|rest| rest.components().next())
                .map(|first| plans.join(first).join("plan.md"))
                .filter(|main| main.is_file());
            found.insert(main.unwrap_or(path));
        }
    }
    let mut lines = String::new();
    for path in found {
        let body = read(&path).map_err(Error::Read)?;
        let file = relative(root, &path);
        match adr::front_matter(&body) {
            Ok((mut fm, _)) if fm.contains_key("id") => {
                let mut take = |key: &str| fm.remove(key).unwrap_or_default();
                let (id, status, title) = (take("id"), take("status"), take("title"));
                let _ = writeln!(lines, "  {id} ({status}) {title}\n    {file}");
            }
            _ => {
                let _ = writeln!(lines, "  {file}");
            }
        }
    }

    Ok(listed("Plans", &lines))
}

/// A headed list, or the head saying it is empty.
fn listed(head: &str, lines: &str) -> String {
    if lines.is_empty() {
        format!("{head}: none\n")
    } else {
        format!("{head}:\n{lines}")
    }
}

#[cfg(test)]
mod tests;
