//! The skills a reviewer agent names in its front matter. The review
//! runs each agent as the session's own, `claude --agent`, and the
//! command line preloads a skill only into a subagent, and none under
//! `--disable-slash-commands`, so the harness reads each named skill
//! from the tree that holds the agent and hands its text to the run
//! itself ([`crate::runner`]).

use std::path::Path;

/// The directory of the skills, relative to the tree.
pub const DIR: &str = ".claude/skills";
/// The most the text of one agent's skills may hold, in bytes: it goes
/// to the run as one argument of its command line, which the system
/// caps at 128 KiB.
pub const LIMIT: usize = 64 * 1024;

/// One skill, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    /// The text of its `SKILL.md` after the front matter.
    pub text: String,
}

/// The names a front matter `skills` value lists, comma-separated, each
/// once.
#[must_use]
pub fn listed(value: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in value.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        if !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
    }

    names
}

/// The directory of skill `name`, relative to the tree.
#[must_use]
pub fn dir_of(name: &str) -> String {
    format!("{DIR}/{name}")
}

/// Reads each of `names` from the tree at `tree`.
///
/// # Errors
///
/// Fails on a name that is no skill's, a skill the tree does not hold,
/// or skills whose text is past [`LIMIT`] together.
pub fn load(tree: &Path, names: &[String]) -> Result<Vec<Skill>, String> {
    let skills: Vec<Skill> = names
        .iter()
        .map(|name| one(tree, name))
        .collect::<Result<_, _>>()?;
    let size: usize = skills.iter().map(|s| s.text.len()).sum();
    if size > LIMIT {
        return Err(format!(
            "its skills hold {size} bytes, past the {LIMIT} a run takes"
        ));
    }

    Ok(skills)
}

/// Reads skill `name`. Its `SKILL.md` must be a regular file that no
/// link leads to: a link could hand a run any file of the machine.
fn one(tree: &Path, name: &str) -> Result<Skill, String> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if !name.chars().all(plain) {
        return Err(format!("names the skill {name:?}, which is no skill name"));
    }
    let rel = format!("{}/SKILL.md", dir_of(name));
    if !crate::added::regular(tree, Path::new(&rel)) {
        return Err(format!(
            "names the skill {name}, but no file {rel} is there"
        ));
    }
    let body = std::fs::read_to_string(tree.join(&rel)).map_err(|e| format!("read {rel}: {e}"))?;
    let text = after_front_matter(&body).to_owned();

    Ok(Skill {
        name: name.to_owned(),
        text,
    })
}

/// `body` without its front matter, when it has one. A skill's front
/// matter may nest, which the agents' flat reader refuses, so it is
/// only cut off here, never read.
fn after_front_matter(body: &str) -> &str {
    body.strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(body, |(_, text)| text)
}

/// What a run of an agent naming `skills` is told of them; none when it
/// names none.
#[must_use]
pub fn prompt(skills: &[Skill]) -> Option<String> {
    (!skills.is_empty()).then(|| {
        skills
            .iter()
            .map(|s| {
                format!(
                    "Your definition names the skill `{}`, from `{}/`. Follow it:\n\n{}",
                    s.name,
                    dir_of(&s.name),
                    s.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    })
}

/// Every regular file of skill `name` in the tree at `tree`, by its
/// path relative to the tree, with its bytes; none for a skill the tree
/// does not hold. A link is left out.
///
/// # Errors
///
/// Fails when a directory or a file of the skill cannot be read.
pub fn files(tree: &Path, name: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    let mut stack = vec![dir_of(name)];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(tree.join(&dir)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            listed => listed.map_err(|e| format!("read {dir}: {e}"))?,
        };
        for entry in entries {
            let entry = entry.map_err(|e| format!("read {dir}: {e}"))?;
            let rel = format!("{dir}/{}", entry.file_name().to_string_lossy());
            let kind = entry.file_type().map_err(|e| format!("read {rel}: {e}"))?;
            if kind.is_dir() {
                stack.push(rel);
            } else if kind.is_file() {
                let bytes =
                    std::fs::read(tree.join(&rel)).map_err(|e| format!("read {rel}: {e}"))?;
                out.push((rel, bytes));
            }
        }
    }
    out.sort();

    Ok(out)
}

#[cfg(test)]
mod tests;
