//! The reviewer components: every agent the review bundle can dispatch
//! (ENG-28), their deep instances, and every other agent under
//! `.claude/agents`, which a skill consults; each read from the tree
//! under evaluation with the model, effort, turn budget and tools its
//! front matter names.

use std::fs;
use std::path::Path;

use review_bundle::dispatch::{
    DEEP_GENERALISTS, FIXED_SPECIALISTS, GENERALISTS, MODEL, model_specialist, section_specialist,
};
use sha2::{Digest, Sha256};

use crate::skill::{self, Skill};

/// A consultant's turn budget when its front matter names none: the
/// skills that consult one run it with the session's budget, so the
/// evaluation holds it to one fixed budget. A generalist and a
/// specialist name their own, and no other text states it.
pub const CONSULTANT_TURNS: usize = 40;
/// The model a consultant runs on when its front matter names none:
/// the skills that consult one run it on the session's model, so the
/// evaluation holds it to one fixed model.
pub const CONSULTANT_MODEL: &str = "claude-sonnet-5-5";
/// The directory of the agents, relative to the tree.
const AGENTS: &str = ".claude/agents";
/// The prefixes of the specialists the dispatch instantiates per SRS
/// section and per domain-model file.
const SECTION_PREFIX: &str = "srs-";
const MODEL_PREFIX: &str = "domain-model-";
/// The sentences that hold an agent other than a specialist, which is
/// held by its kind, to one finding per line in a fixed shape, however a
/// file wraps them.
const ONE_LINE_EACH: [&str; 3] = [
    "each on one line",
    "every line of the report is a finding or the outcome",
    "every line is a finding or the outcome",
];

/// What a component is in the review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Generalist,
    Specialist,
    /// An agent under `.claude/agents` the review bundle never
    /// dispatches: a skill consults it on a change, or a developer
    /// does. It answers in text, as a generalist does, and writes
    /// nothing.
    Consultant,
}

impl Kind {
    /// The word for it.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Generalist => "generalist",
            Self::Specialist => "specialist",
            Self::Consultant => "consultant",
        }
    }
}

/// One reviewer component, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Component {
    pub name: String,
    pub kind: Kind,
    /// Its file, relative to the tree.
    pub file: String,
    pub text: String,
    /// The model its front matter names.
    pub model: String,
    pub effort: String,
    pub max_turns: usize,
    pub tools: Vec<String>,
    /// Whether its report holds one finding per line in the fixed
    /// shape, which the grader then holds it to.
    pub strict_lines: bool,
    /// The skills its front matter names, read from the same tree.
    pub skills: Vec<Skill>,
}

impl Component {
    /// Everything the run is told of the component: its file, then the
    /// text of each skill it names. What a scorecard hashes.
    #[must_use]
    pub fn definition(&self) -> String {
        std::iter::once(self.text.as_str())
            .chain(self.skills.iter().map(|s| s.text.as_str()))
            .collect()
    }
}

/// Every component's name: the generalists, their
/// deep instances, the fixed specialists, a specialist per SRS section
/// and domain-model file under `root`, and every other agent under
/// `.claude/agents` there; sorted.
///
/// # Errors
///
/// Fails when the sections, the model files or the agents cannot be
/// listed.
pub fn names(root: &Path) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = GENERALISTS.iter().map(|n| (*n).to_owned()).collect();
    out.extend(DEEP_GENERALISTS.iter().map(|n| (*n).to_owned()));
    out.extend(FIXED_SPECIALISTS.iter().map(|(n, _)| (*n).to_owned()));
    for path in markdown_files(root, "docs/srs")? {
        out.extend(section_specialist(&path));
    }
    for path in markdown_files(root, MODEL.trim_end_matches('/'))? {
        let file = path
            .strip_prefix(MODEL)
            .and_then(|f| f.strip_suffix(".md"))
            .unwrap_or_default();
        out.extend(model_specialist(file));
    }
    for path in markdown_files(root, AGENTS)? {
        let name = path
            .strip_prefix(AGENTS)
            .and_then(|f| f.strip_prefix('/'))
            .and_then(|f| f.strip_suffix(".md"))
            .unwrap_or_default();
        out.push(name.to_owned());
    }
    out.sort();
    out.dedup();

    Ok(out)
}

/// The Markdown files directly under `dir` of `root`, as paths relative
/// to the root, sorted.
fn markdown_files(root: &Path, dir: &str) -> Result<Vec<String>, String> {
    let entries = fs::read_dir(root.join(dir))
        .and_then(|entries| entries.collect::<Result<Vec<_>, _>>())
        .map_err(|e| format!("read {dir}: {e}"))?;
    let mut out = Vec::new();
    for name in entries.iter().map(fs::DirEntry::file_name) {
        let name = name
            .into_string()
            .map_err(|n| format!("{dir}/{} is not UTF-8", n.to_string_lossy()))?;
        if name.ends_with(".md") {
            out.push(format!("{dir}/{name}"));
        }
    }
    out.sort();

    Ok(out)
}

/// What `name` is in the review: a specialist when the dispatch can
/// name it, a consultant when it cannot.
#[must_use]
pub fn kind_of(name: &str) -> Kind {
    if GENERALISTS.contains(&name) || DEEP_GENERALISTS.contains(&name) {
        Kind::Generalist
    } else if FIXED_SPECIALISTS.iter().any(|(n, _)| *n == name)
        || name.starts_with(SECTION_PREFIX)
        || name.starts_with(MODEL_PREFIX)
    {
        Kind::Specialist
    } else {
        Kind::Consultant
    }
}

/// The component whose cases `name` runs: itself, or for a deep
/// instance the generalist it is an instance of.
#[must_use]
pub fn suite_of(name: &str) -> String {
    GENERALISTS
        .iter()
        .zip(DEEP_GENERALISTS)
        .find(|(_, deep)| *deep == name)
        .map_or(name, |(normal, _)| normal)
        .to_owned()
}

/// `name`'s file, relative to the tree.
#[must_use]
pub fn file_of(name: &str) -> String {
    format!("{AGENTS}/{name}.md")
}

/// A short hash of `text`, to say what was evaluated.
#[must_use]
pub fn hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// The front matter keys a reviewer agent may carry. Any other key, such as `hooks`,
/// `mcpServers` or `permissionMode`, could start a process or widen the
/// agent's reach when the harness runs the definition under test with
/// the review's token, so the harness refuses it before any run (I4).
pub const AGENT_KEYS: [&str; 8] = [
    "name",
    "description",
    "tools",
    "model",
    "effort",
    "maxTurns",
    "generalist",
    "skills",
];
/// The tools a component of any kind may list: every agent of the
/// review reads and writes nothing; a specialist's report is assembled
/// from its run log.
pub const TOOL_SET: [&str; 3] = ["Read", "Grep", "Glob"];

/// Reads component `name`, and each skill it names, from the tree at
/// `tree`.
///
/// # Errors
///
/// Fails when its file cannot be read, a skill it names does not load
/// ([`crate::skill::load`]), its front matter does not read,
/// names a key or a tool the component may not carry, or names no
/// model or no turn budget while the component is no consultant, or
/// its turn budget is not a number.
pub fn load(tree: &Path, name: &str) -> Result<Component, String> {
    let file = file_of(name);
    let text = fs::read_to_string(tree.join(&file)).map_err(|e| format!("read {file}: {e}"))?;
    let kind = kind_of(name);
    let (fields, _) = adr::front_matter(&text).map_err(|e| format!("{file}: {e}"))?;
    allowed_keys(&file, &fields, &AGENT_KEYS)?;
    let field = |key: &str| fields.get(key).map_or("", String::as_str).to_owned();
    let model = match (kind, field("model")) {
        (Kind::Consultant, model) if model.is_empty() => CONSULTANT_MODEL.to_owned(),
        (_, model) if model.is_empty() => return Err(format!("{file}: names no model")),
        (_, model) => model,
    };

    let skills =
        skill::load(tree, &skill::listed(&field("skills"))).map_err(|e| format!("{file}: {e}"))?;
    // Every specialist's report is assembled from its log one line per
    // finding, whatever its wording says; another agent is held so only
    // where its wording or a skill's asks for it.
    let strict_lines = kind == Kind::Specialist
        || one_finding_per_line(&text)
        || skills.iter().any(|s| one_finding_per_line(&s.text));

    let tools: Vec<String> = field("tools")
        .split(',')
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .collect();
    allowed_tools(&file, kind, &tools)?;
    let max_turns = match (kind, field("maxTurns").as_str()) {
        (Kind::Consultant, "") => CONSULTANT_TURNS,
        (_, "") => return Err(format!("{file}: names no maxTurns")),
        (_, turns) => turns
            .parse()
            .map_err(|_| format!("{file}: maxTurns {turns} is not a number"))?,
    };

    Ok(Component {
        name: name.to_owned(),
        kind,
        file,
        text,
        model,
        effort: field("effort"),
        max_turns,
        tools,
        strict_lines,
        skills,
    })
}

/// The model component `name`, whose file reads `text`, runs on: the
/// one its front matter names, or the consultants' when a consultant
/// names none; empty when its front matter does not read, which its
/// [`load`] refuses.
pub fn model_of(name: &str, text: &str) -> String {
    let named = adr::front_matter(text)
        .ok()
        .and_then(|(fields, _)| fields.get("model").cloned())
        .unwrap_or_default();
    if named.is_empty() && kind_of(name) == Kind::Consultant {
        return CONSULTANT_MODEL.to_owned();
    }

    named
}

/// Whether `text` holds a sentence that has a report hold one finding
/// per line, however the file wraps it.
fn one_finding_per_line(text: &str) -> bool {
    let flat = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();

    ONE_LINE_EACH.iter().any(|marker| flat.contains(marker))
}

/// Refuses a front matter key of `file` outside `allowed`.
fn allowed_keys(
    file: &str,
    fields: &std::collections::BTreeMap<String, String>,
    allowed: &[&str],
) -> Result<(), String> {
    match fields.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(key) => Err(format!(
            "{file}: front matter names {key}, which a reviewer component may not"
        )),
        None => Ok(()),
    }
}

/// Refuses a tool of `file` that a component of `kind` may not use.
fn allowed_tools(file: &str, kind: Kind, tools: &[String]) -> Result<(), String> {
    match tools.iter().find(|t| !TOOL_SET.contains(&t.as_str())) {
        Some(tool) => Err(format!(
            "{file}: lists tool {tool}, which a {} may not",
            kind.word()
        )),
        None => Ok(()),
    }
}

/// Every component of `root`'s review, read from the tree at `tree`.
///
/// # Errors
///
/// Fails as [`names`] and [`load`] do.
pub fn catalog(root: &Path, tree: &Path) -> Result<Vec<Component>, String> {
    names(root)?.iter().map(|name| load(tree, name)).collect()
}

#[cfg(test)]
mod tests;
