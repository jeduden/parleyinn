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

/// The names the agent file `text` lists under `skills` in its front
/// matter; none when it lists none or its front matter does not read,
/// which its [`crate::component::load`] refuses.
#[must_use]
pub fn named(text: &str) -> Vec<String> {
    adr::front_matter(text)
        .ok()
        .and_then(|(fields, _)| fields.get("skills").map(|v| listed(v)))
        .unwrap_or_default()
}

/// The directory of skill `name`, relative to the tree.
#[must_use]
pub fn dir_of(name: &str) -> String {
    format!("{DIR}/{name}")
}

/// Refuses a `name` that is no skill's, before it becomes a path: an
/// agent file comes from the evaluated tree, and one naming `../x` would
/// have a caller read, remove or write outside the skills.
fn plain(name: &str) -> Result<(), String> {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if name.is_empty() || !name.chars().all(allowed) {
        return Err(format!("names the skill {name:?}, which is no skill name"));
    }

    Ok(())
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
    plain(name)?;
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
/// Fails on a name that is no skill's, or when a directory or a file of
/// the skill cannot be read.
pub fn files(tree: &Path, name: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    plain(name)?;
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

/// Puts skill `name` of the tree at `tree` into the one at `into`, in
/// place of what that one holds of it, so an agent run there reads this
/// one. It reads the skill first, which refuses a name that is no
/// skill's: one that does not read replaces none.
///
/// # Errors
///
/// Fails on a name that is no skill's, before it removes anything, or
/// when what is there cannot be removed, or a file of the skill cannot be
/// read or copied.
pub fn place(tree: &Path, name: &str, into: &Path) -> Result<(), String> {
    let found = files(tree, name)?;
    let dir = into.join(dir_of(name));
    match std::fs::remove_dir_all(&dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("remove {}: {e}", dir.display()));
        }
        _ => {}
    }
    for (rel, bytes) in found {
        let to = into.join(&rel);
        to.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&to, bytes))
            .map_err(|e| format!("copy {rel} to {}: {e}", into.display()))?;
    }

    Ok(())
}

/// [`place`]s each skill the agent file `text` names: an agent whose file
/// is copied to another tree runs there only with its skills beside it.
///
/// # Errors
///
/// Fails as [`place`] does.
pub fn place_named(tree: &Path, text: &str, into: &Path) -> Result<(), String> {
    named(text)
        .iter()
        .try_for_each(|name| place(tree, name, into))
}

#[cfg(test)]
mod tests;
