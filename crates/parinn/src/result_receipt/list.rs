//! The list of checks (ENG-42): one check to a line, its fields
//! separated by `|`, its name the first. A line is empty or starts with
//! `#` to say nothing. The entry a result binds to is the whole line's
//! bytes, so a substituted command never counts.

use std::fmt;

use record::digest::Digest;

/// One check of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Check {
    pub(crate) name: String,
    /// SHA-256 of the line, newline excluded.
    pub(crate) entry_digest: Digest,
}

/// The list of checks and its digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckList {
    /// SHA-256 of the file's bytes.
    pub(crate) digest: Digest,
    pub(crate) checks: Vec<Check>,
}

/// Why a list of checks does not read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ListError {
    /// A line is not UTF-8.
    NotText { line: usize },
    /// A check has no name, or one with white space in it, which no
    /// planned command could hold.
    BadName { line: usize },
    /// Two checks share a name.
    Duplicate { name: String },
}

impl fmt::Display for ListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotText { line } => write!(f, "list of checks line {line} is not text"),
            Self::BadName { line } => {
                write!(f, "list of checks line {line} has no usable check name")
            }
            Self::Duplicate { name } => write!(f, "list of checks names {name} twice"),
        }
    }
}

impl std::error::Error for ListError {}

impl CheckList {
    /// The list `bytes` spell.
    ///
    /// # Errors
    ///
    /// Fails on a line that is not text, a check without a usable name
    /// and a name used twice.
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, ListError> {
        let mut checks: Vec<Check> = Vec::new();
        for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
            let number = i + 1;
            let text =
                std::str::from_utf8(line).map_err(|_| ListError::NotText { line: number })?;
            if text.trim().is_empty() || text.starts_with('#') {
                continue;
            }
            let name = text.split('|').next().unwrap_or_default().trim();
            if name.is_empty() || name.contains(char::is_whitespace) {
                return Err(ListError::BadName { line: number });
            }
            if checks.iter().any(|c| c.name == name) {
                return Err(ListError::Duplicate {
                    name: name.to_owned(),
                });
            }
            checks.push(Check {
                name: name.to_owned(),
                entry_digest: Digest::of(&[line]),
            });
        }

        Ok(Self {
            digest: Digest::of(&[bytes]),
            checks,
        })
    }

    /// The check named `name`.
    pub(crate) fn find(&self, name: &str) -> Option<&Check> {
        self.checks.iter().find(|c| c.name == name)
    }
}

#[cfg(test)]
mod tests;
