//! The planned command of each check (ENG-42): the one Bash tool call
//! the editing run makes to run it, which `make` finds in the record
//! byte for byte. Every word of it is plain, with no white space and no
//! shell metacharacter, so the command reads one way only.

use std::fmt;

use serde_json::{Value, json};

use super::list::{Check, CheckList};

/// What a planned command is built from: the check script, the list of
/// checks it reads and the program that runs one check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Planner<'a> {
    script: &'a str,
    checks: &'a str,
    run: &'a str,
}

/// A word no planned command may hold: what holds it, a flag or a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotPlain {
    pub(crate) what: String,
}

impl fmt::Display for NotPlain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} holds white space or a shell metacharacter, so no planned command can name it",
            self.what
        )
    }
}

impl std::error::Error for NotPlain {}

/// Whether `word` reads the same to every shell: not empty, and only
/// ASCII letters, digits and `-_./:+,@%`.
pub(crate) fn plain(word: &str) -> bool {
    !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:+,@%".contains(c))
}

impl<'a> Planner<'a> {
    /// The planner of `script`, run over the list of checks at `checks`
    /// with the program `run`.
    ///
    /// # Errors
    ///
    /// Names the flag whose value is not plain.
    pub(crate) fn new(script: &'a str, checks: &'a str, run: &'a str) -> Result<Self, NotPlain> {
        for (flag, word) in [("--script", script), ("--checks", checks), ("--run", run)] {
            if !plain(word) {
                return Err(NotPlain {
                    what: flag.to_owned(),
                });
            }
        }

        Ok(Self {
            script,
            checks,
            run,
        })
    }

    /// The command that runs `check`, as one tool call.
    ///
    /// # Errors
    ///
    /// Fails on a check whose name is not plain.
    pub(crate) fn command(&self, check: &Check) -> Result<String, NotPlain> {
        if !plain(&check.name) {
            return Err(NotPlain {
                what: format!("check {:?}", check.name),
            });
        }

        Ok(format!(
            "{} --checks {} --entry {} --run {} {}",
            self.script,
            self.checks,
            check.entry_digest.to_hex(),
            self.run,
            check.name
        ))
    }
}

/// What `parinn result-receipt plan` prints: the list's digest and each
/// check with its entry digest and planned command.
///
/// # Errors
///
/// As [`Planner::command`].
pub(crate) fn plan(list: &CheckList, planner: &Planner) -> Result<Value, NotPlain> {
    let checks = list
        .checks
        .iter()
        .map(|c| {
            Ok(json!({
                "name": c.name,
                "entry_digest": c.entry_digest.to_hex(),
                "command": planner.command(c)?,
            }))
        })
        .collect::<Result<Vec<Value>, NotPlain>>()?;

    Ok(json!({"list_digest": list.digest.to_hex(), "checks": checks}))
}

#[cfg(test)]
mod tests;
