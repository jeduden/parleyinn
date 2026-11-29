//! The ignore rules a worktree match follows (REC-27): a conservative
//! subset of git's `.gitignore` and `info/exclude`.
//!
//! A pattern is a literal name, `*` matching within one path component;
//! a leading `/` or a `/` within anchors it to its file's directory, and
//! a trailing `/` makes it match a directory only. Negation with `!`,
//! `**`, `?`, `[` and escapes are refused, never guessed: the match is
//! then undecided, so a rule this module does not follow can make the
//! worktree's state unknown but never make it match. With no negation,
//! the order of the rules does not change what they ignore.

use crate::deadline::check;
use crate::{Deadline, Error};

/// The longest pattern read.
pub(crate) const MAX_PATTERN: usize = 1024;

/// The most patterns one file holds.
pub(crate) const MAX_PATTERNS: usize = 4096;

/// The patterns matched between two asks of the deadline, so a path is
/// not slowed by an ask per pattern and a long file still stops on time.
pub(crate) const PATTERNS_PER_POLL: usize = 256;

const REFUSED: Error = Error::Unsupported("ignore pattern");

/// One rule of an ignore file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pattern {
    parts: Vec<Vec<u8>>,
    anchored: bool,
    dir_only: bool,
}

/// Whether `name` matches `pattern`, in which `*` stands for any run of
/// bytes. Neither holds a `/`.
pub(crate) fn glob(pattern: &[u8], name: &[u8]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match pattern.get(p) {
            Some(b'*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(&b) if b == name[n] => (p, n) = (p + 1, n + 1),
            _ => match star {
                Some((at, from)) => {
                    (p, n) = (at + 1, from + 1);
                    star = Some((at, from + 1));
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&b| b == b'*')
}

/// The pattern `line` holds, `None` for a blank line or a comment.
fn pattern(line: &[u8]) -> Result<Option<Pattern>, Error> {
    let mut line = line;
    while let Some(rest) = line.strip_suffix(b" ") {
        line = rest;
    }
    if line.is_empty() || line.starts_with(b"#") {
        return Ok(None);
    }
    let refused = line.len() > MAX_PATTERN
        || line.starts_with(b"!")
        || line
            .iter()
            .any(|b| matches!(b, b'\\' | b'?' | b'[' | b'\r'))
        || line.windows(2).any(|w| w == b"**");
    if refused {
        return Err(REFUSED);
    }
    let (line, dir_only) = line
        .strip_suffix(b"/")
        .map_or((line, false), |rest| (rest, true));
    let anchored = line.contains(&b'/');
    let line = line.strip_prefix(b"/").unwrap_or(line);
    let parts: Vec<Vec<u8>> = line.split(|&b| b == b'/').map(<[u8]>::to_vec).collect();
    if parts.iter().any(Vec::is_empty) {
        return Err(REFUSED);
    }
    Ok(Some(Pattern {
        parts,
        anchored,
        dir_only,
    }))
}

/// The patterns of the ignore file whose bytes are `text`.
///
/// # Errors
///
/// [`Error::Unsupported`] for a pattern outside the subset;
/// [`Error::TooLarge`] past [`MAX_PATTERNS`].
pub(crate) fn parse(text: &[u8]) -> Result<Vec<Pattern>, Error> {
    let mut patterns = Vec::new();
    for line in text.split(|&b| b == b'\n') {
        patterns.extend(pattern(line)?);
        if patterns.len() > MAX_PATTERNS {
            return Err(Error::TooLarge("ignore file"));
        }
    }
    Ok(patterns)
}

impl Pattern {
    /// Whether the pattern matches `rel`, a path relative to its file's
    /// directory, naming a directory when `is_dir`.
    pub(crate) fn matches(&self, rel: &[u8], is_dir: bool) -> bool {
        if self.dir_only && !is_dir {
            return false;
        }
        let mut names = rel.split(|&b| b == b'/');
        if !self.anchored {
            let name = names.next_back().unwrap_or_default();
            return self.parts.iter().all(|part| glob(part, name));
        }
        self.parts
            .iter()
            .all(|part| names.next().is_some_and(|name| glob(part, name)))
            && names.next().is_none()
    }
}

/// The ignore files in force at a point of the walk: each directory's,
/// with the path of the directory it is in, the outermost first.
#[derive(Debug, Default)]
pub(crate) struct Rules {
    frames: Vec<(Vec<u8>, Vec<Pattern>)>,
}

impl Rules {
    /// Puts the patterns of the directory `base` in force.
    pub(crate) fn push(&mut self, base: &[u8], patterns: Vec<Pattern>) {
        self.frames.push((base.to_vec(), patterns));
    }

    /// Takes the innermost directory's patterns out of force.
    pub(crate) fn pop(&mut self) {
        self.frames.pop();
    }

    /// Whether `rel`, a path relative to the worktree's root naming a
    /// directory when `is_dir`, is ignored. The deadline is asked before
    /// each [`PATTERNS_PER_POLL`] patterns matched.
    ///
    /// # Errors
    ///
    /// [`Error::Deadline`] once the deadline passes.
    pub(crate) fn ignored(
        &self,
        rel: &[u8],
        is_dir: bool,
        deadline: &dyn Deadline,
    ) -> Result<bool, Error> {
        let in_force = self.frames.iter().filter_map(|(base, patterns)| {
            let below = if base.is_empty() {
                Some(rel)
            } else {
                rel.strip_prefix(base.as_slice())
                    .and_then(|rest| rest.strip_prefix(b"/"))
            };
            below.map(|below| patterns.iter().map(move |pattern| (below, pattern)))
        });
        for (n, (below, pattern)) in in_force.flatten().enumerate() {
            if n % PATTERNS_PER_POLL == 0 {
                check(deadline)?;
            }
            if pattern.matches(below, is_dir) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests;
