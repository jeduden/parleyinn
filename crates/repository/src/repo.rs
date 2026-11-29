//! Where a clone keeps its files, and what format they are in.

use std::fs;
use std::path::{Path, PathBuf};

use crate::Error;
use crate::fsio::read_limited;

/// The largest `config` read.
pub(crate) const MAX_CONFIG: u64 = 1 << 20;

/// The largest `commondir` read.
const MAX_COMMONDIR: u64 = 4096;

/// A git directory opened for reading. A linked worktree keeps its own
/// `HEAD` apart from the objects, references and configuration of the
/// repository it belongs to, which `commondir` names.
#[derive(Debug)]
pub(crate) struct Repo {
    /// The directory `HEAD` is in.
    pub(crate) head_dir: PathBuf,
    /// The directory the objects, references and configuration are in.
    pub(crate) common_dir: PathBuf,
}

impl Repo {
    /// Opens the git directory `git_dir`, a repository's own or a linked
    /// worktree's.
    ///
    /// # Errors
    ///
    /// [`Error::UnsupportedObjectFormat`] for a repository that stores
    /// its objects in SHA-256; [`Error::Unsupported`] for one that keeps
    /// its references in reftable; [`Error::Io`] when `git_dir` cannot
    /// be read.
    pub(crate) fn open(git_dir: &Path) -> Result<Self, Error> {
        fs::metadata(git_dir).map_err(Error::io("a git directory"))?;
        let common_dir = common_dir_of(git_dir)?;
        if let Some(config) = read_limited(&common_dir, "config", MAX_CONFIG)? {
            check_config(&String::from_utf8_lossy(&config))?;
        }
        Ok(Self {
            head_dir: git_dir.to_path_buf(),
            common_dir,
        })
    }

    /// The directory of the loose objects and packs.
    pub(crate) fn objects_dir(&self) -> PathBuf {
        self.common_dir.join("objects")
    }
}

/// The directory the objects, references and configuration of the git
/// directory `git_dir` are in: `git_dir` itself, or the one its
/// `commondir` names. A linked worktree's `commondir` is `../..`, an
/// ancestor of its git directory; a `commondir` naming any other place
/// is a hostile clone pointing the reader elsewhere and is refused. Both
/// are resolved first, so a link cannot make a place look like an
/// ancestor.
fn common_dir_of(git_dir: &Path) -> Result<PathBuf, Error> {
    let Some(bytes) = read_limited(git_dir, "commondir", MAX_COMMONDIR)? else {
        return Ok(git_dir.to_path_buf());
    };
    let target = git_dir.join(String::from_utf8_lossy(&bytes).trim());
    let common = fs::canonicalize(target).map_err(Error::io("a git directory"))?;
    let own = fs::canonicalize(git_dir).map_err(Error::io("a git directory"))?;
    if own.starts_with(&common) {
        Ok(common)
    } else {
        Err(Error::Unsupported(
            "common directory outside the git directory's ancestors",
        ))
    }
}

/// `line` without its comment, which starts at a `#` or `;` outside
/// quotes.
fn uncommented(line: &str) -> &str {
    let (mut quoted, mut escaped) = (false, false);
    for (at, c) in line.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => quoted = !quoted,
            '#' | ';' if !quoted => return &line[..at],
            _ => {}
        }
    }
    line
}

/// A value as git reads it: its quotes taken out and its escapes
/// resolved, its case kept, as a path's matters.
fn unquote(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.trim().chars();
    while let Some(c) = chars.next() {
        match (c, c == '\\') {
            ('"', _) => {}
            (_, true) => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            },
            _ => out.push(c),
        }
    }
    out
}

/// The key and value of a configuration line without its comment, the
/// key in lowercase and the value as [`unquote`] gives it.
fn entry(line: &str) -> Option<(String, String)> {
    let (key, value) = line.split_once('=')?;
    Some((key.trim().to_ascii_lowercase(), unquote(value)))
}

/// Refuses an `extensions` setting this crate cannot read.
fn check_extension(key: &str, value: &str) -> Result<(), Error> {
    match key {
        "objectformat" if value != "sha1" => Err(Error::UnsupportedObjectFormat),
        "refstorage" if value != "files" => Err(Error::Unsupported("reference storage")),
        _ => Ok(()),
    }
}

/// Whether a quote is open at the end of `line`, which starts inside one
/// when `quoted`, and whether a comment starts in it.
fn scan(line: &str, mut quoted: bool) -> (bool, bool) {
    let mut escaped = false;
    for c in line.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => quoted = !quoted,
            '#' | ';' if !quoted => return (quoted, true),
            _ => {}
        }
    }
    (quoted, false)
}

/// The lines of `text` as git reads them: one that ends in a backslash
/// escaping nothing, outside a comment, goes on in the next. Each line
/// is scanned once, its quote carried on, so the cost stays linear.
fn joined(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut held = String::new();
    let mut quoted = false;
    for line in text.lines() {
        let (open, commented) = scan(line, quoted);
        held.push_str(line);
        let trailing = line.bytes().rev().take_while(|&b| b == b'\\').count();
        if trailing % 2 == 1 && !commented {
            held.pop();
            quoted = open;
        } else {
            lines.push(std::mem::take(&mut held));
            quoted = false;
        }
    }
    if !held.is_empty() {
        lines.push(held);
    }
    lines
}

/// Each setting of a configuration, in order: its section, its key and
/// its value as [`entry`] gives them. A key with no `=` holds `true`, as
/// git reads it.
pub(crate) fn settings(text: &str) -> Vec<(String, String, String)> {
    let mut section = String::new();
    let mut found = Vec::new();
    for line in &joined(text) {
        let mut rest = line.trim();
        if let Some(inner) = rest.strip_prefix('[') {
            let (name, after) = inner.split_once(']').unwrap_or((inner, ""));
            section = name.trim().to_ascii_lowercase();
            rest = after.trim();
        }
        let bare = uncommented(rest).trim();
        if bare.is_empty() {
            continue;
        }
        if let Some((key, value)) = entry(bare) {
            found.push((section.clone(), key, value));
        } else {
            found.push((
                section.clone(),
                bare.to_ascii_lowercase(),
                "true".to_owned(),
            ));
        }
    }
    found
}

/// Refuses a configuration that declares an object format or a
/// reference storage this crate does not read.
pub(crate) fn check_config(text: &str) -> Result<(), Error> {
    for (section, key, value) in settings(text) {
        if section == "extensions" {
            check_extension(&key, &value.to_ascii_lowercase())?;
        }
    }
    Ok(())
}

/// Whether a setting leaves a worktree match decidable: it does not
/// convert content, name rules this crate does not read, move the
/// worktree or include other configuration. A setting that only changes
/// how git compares names or modes can make the worktree differ, never
/// match, so it passes.
#[cfg(target_os = "linux")]
pub(crate) fn decidable(section: &str, key: &str, value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    let falsy = matches!(value.as_str(), "false" | "no" | "off" | "0" | "");
    match (section, key) {
        _ if section.starts_with("include") => false,
        ("core", "autocrlf" | "bare" | "sparsecheckout") => falsy,
        ("core", "excludesfile" | "attributesfile" | "worktree") => false,
        ("extensions", "worktreeconfig") => falsy,
        _ => true,
    }
}

/// Refuses a configuration under which a worktree match (REC-27) cannot
/// be decided; see [`decidable`].
///
/// # Errors
///
/// [`Error::Unsupported`] for such a setting.
#[cfg(target_os = "linux")]
pub(crate) fn check_worktree_config(text: &str) -> Result<(), Error> {
    if settings(text).iter().all(|(s, k, v)| decidable(s, k, v)) {
        Ok(())
    } else {
        Err(Error::Unsupported("git configuration setting"))
    }
}

#[cfg(test)]
mod tests;
