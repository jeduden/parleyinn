//! The model one agent runs on, overridden for a comparison (ENG-32): the
//! stability measurement can review one snapshot with one reviewer component
//! on another model, to compare that component on two models. An override
//! is `<agent>=<model>`: the agent is a component whose file
//! `.claude/agents/<agent>.md` the tree holds, the model one of
//! [`ALIASES`] or a `claude-` model id. [`apply`] rewrites the `model:`
//! line of that file's front matter and nothing else, in the tree it is
//! handed, which the workflow gives its work directory (main's tree),
//! never the pull request's.

use std::fs;
use std::path::{Path, PathBuf};

use crate::component::{AGENTS, file_of};

/// The model names the harness takes besides a full model id.
pub const ALIASES: [&str; 3] = ["haiku", "sonnet", "opus"];

/// The longest a model id or an agent name is.
const LONGEST: usize = 64;

/// One agent on another model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Override {
    pub agent: String,
    pub model: String,
}

/// Whether `s` is lowercase letters, digits and dashes alone, of a bounded
/// length, and starts with a letter or a digit.
fn is_word(s: &str) -> bool {
    s.len() <= LONGEST
        && s.bytes().next().is_some_and(|b| b != b'-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether `model` is one the harness takes: an alias, or `claude-`
/// and then lowercase words joined by single dashes.
fn is_model(model: &str) -> bool {
    ALIASES.contains(&model)
        || (model.starts_with("claude-")
            && is_word(model)
            && !model.ends_with('-')
            && !model.contains("--"))
}

/// Reads `spec`, `<agent>=<model>`.
///
/// # Errors
///
/// Fails when it is not of that form, the agent's name is not lowercase
/// letters, digits and dashes, or the model is neither an alias nor a
/// `claude-` model id of that alphabet.
pub fn parse(spec: &str) -> Result<Override, String> {
    let (agent, model) = spec
        .split_once('=')
        .ok_or_else(|| format!("override {spec:?} is not <agent>=<model>"))?;
    if !is_word(agent) {
        return Err(format!(
            "override agent {agent:?}: a name is lowercase letters, digits and dashes"
        ));
    }
    if !is_model(model) {
        return Err(format!(
            "override model {model:?} is none of {} or a claude- model id",
            ALIASES.join(", ")
        ));
    }

    Ok(Override {
        agent: agent.to_owned(),
        model: model.to_owned(),
    })
}

impl Override {
    /// The override as it was given.
    #[must_use]
    pub fn spec(&self) -> String {
        format!("{}={}", self.agent, self.model)
    }

    /// What an artifact's name carries to tell this run from another,
    /// a dash and then the agent and the model; its alphabet is the
    /// names' own, so it needs no escaping.
    #[must_use]
    pub fn suffix(&self) -> String {
        format!("-{}-{}", self.agent, self.model)
    }

    /// The agent's file under `tree`, which must be a regular file, not
    /// a link out of the tree.
    ///
    /// # Errors
    ///
    /// Fails when `tree` holds no such file.
    pub fn file(&self, tree: &Path) -> Result<PathBuf, String> {
        let file = tree.join(file_of(&self.agent));
        match fs::symlink_metadata(&file) {
            Ok(meta) if meta.is_file() => Ok(file),
            _ => Err(format!(
                "override agent {:?}: no {AGENTS}/{}.md in the tree",
                self.agent, self.agent
            )),
        }
    }

    /// Rewrites the model in the agent's file under `tree`.
    ///
    /// # Errors
    ///
    /// Fails when the file is missing or unreadable, its front matter
    /// names no model, or the file cannot be written.
    pub fn apply(&self, tree: &Path) -> Result<(), String> {
        let file = self.file(tree)?;
        let shown = file.display();
        let text = fs::read_to_string(&file).map_err(|e| format!("read {shown}: {e}"))?;
        let rewritten = rewrite(&text, &self.model).map_err(|e| format!("{shown}: {e}"))?;
        save(&file, &rewritten)
    }
}

/// Writes `text` to `file`.
fn save(file: &Path, text: &str) -> Result<(), String> {
    fs::write(file, text).map_err(|e| format!("write {}: {e}", file.display()))
}

/// `text` with the `model:` line of its front matter naming `model`, every
/// other byte as it was.
///
/// # Errors
///
/// Fails when `text` has no front matter, or it has no `model:` line.
pub fn rewrite(text: &str, model: &str) -> Result<String, String> {
    let mut lines = text.split_inclusive('\n');
    let opening = lines.next().unwrap_or_default();
    if opening.trim_end() != "---" {
        return Err("no front matter".to_owned());
    }
    let mut out = opening.to_owned();
    let mut replaced = false;
    let mut closed = false;
    for line in lines {
        if closed {
            out.push_str(line);
        } else if line.trim_end() == "---" {
            closed = true;
            out.push_str(line);
        } else if !replaced && line.starts_with("model:") {
            replaced = true;
            let ending = &line[line.trim_end().len()..];
            out.push_str(&format!("model: {model}{ending}"));
        } else {
            out.push_str(line);
        }
    }
    match (closed, replaced) {
        (false, _) => Err("front matter is not closed".to_owned()),
        (true, false) => Err("front matter names no model".to_owned()),
        (true, true) => Ok(out),
    }
}

#[cfg(test)]
mod tests;
