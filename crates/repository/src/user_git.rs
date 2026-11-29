//! The OS user's own git configuration (REC-27). Git reads it for every
//! repository beside the clone's own, so a worktree match must see a
//! setting there that converts content, and its ignore rules.
//! Its files are the user's, never a clone's: a link to one is followed.
//! Only the files at git's fixed places are read. A path a setting names,
//! `core.excludesFile` or `core.attributesFile`, is received from
//! configuration and lies outside every root SEC-18 allows, so it is
//! refused and the match is unknown. So is a variable of the
//! environment that makes git read other configuration, such as
//! `GIT_CONFIG_GLOBAL`: the match is unknown, and its error names the
//! variable (I6). The settings `GIT_CONFIG_COUNT` gives are read by
//! their keys alone, never a value, which may hold a secret: one the
//! match honours leaves it unknown, any other changes nothing. The
//! environment is read through a function the caller passes, so a test
//! sets none of it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
use crate::{
    Error, attributes,
    fsio::read_user_file,
    ignore::{self, Pattern},
    repo::{MAX_CONFIG, decidable, settings},
    worktree::MAX_RULES_FILE,
};

/// The variables that make git read configuration other than its files
/// at its fixed places, each with why a worktree match is then
/// undecided. Set, even empty, one leaves the match unknown (I6).
/// `GIT_CONFIG_COUNT` is not among them: [`counted`] reads its keys.
pub(crate) const ENVIRONMENT: [(&str, &str); 5] = [
    (
        "GIT_CONFIG_GLOBAL",
        "git configuration named by GIT_CONFIG_GLOBAL",
    ),
    (
        "GIT_CONFIG_SYSTEM",
        "git configuration named by GIT_CONFIG_SYSTEM",
    ),
    (
        "GIT_CONFIG_PARAMETERS",
        "git configuration given by GIT_CONFIG_PARAMETERS",
    ),
    (
        "GIT_CONFIG_NOSYSTEM",
        "git configuration changed by GIT_CONFIG_NOSYSTEM",
    ),
    ("GIT_CONFIG", "git configuration named by GIT_CONFIG"),
];

/// Where the OS user's own git configuration is, outside any clone, as
/// [`UserGitConfig::standard`] alone names it, and whether the environment
/// leaves a worktree match undecided.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Default))]
pub struct UserGitConfig {
    /// The configuration files, in the order git reads them; one that is
    /// not there is skipped.
    pub(crate) config: Vec<PathBuf>,
    /// The attributes files git reads by default, the system's first;
    /// one that is not there is skipped.
    pub(crate) attributes: Vec<PathBuf>,
    /// The ignore file git reads by default.
    pub(crate) ignore: Option<PathBuf>,
    /// Why the environment leaves a worktree match undecided: the first
    /// of [`ENVIRONMENT`] set.
    pub(crate) environment: Option<&'static str>,
}

impl UserGitConfig {
    /// What git reads for the OS user whose home is `home`, its system
    /// files in `system` (`/etc` for a git installed under `/usr`),
    /// with `environment` giving each variable's value, as
    /// `std::env::var_os` does: `system/gitconfig`, then `git/config` in
    /// the configuration directory (`$XDG_CONFIG_HOME` when it is
    /// absolute, else `home/.config`, as git ignores a relative one),
    /// then `home/.gitconfig`; the attributes of `system/gitattributes`,
    /// then of the `attributes` file beside that `git/config`, and the
    /// `ignore` file there. A variable of [`ENVIRONMENT`] set leaves the
    /// match unknown.
    #[must_use]
    pub fn standard(
        home: &Path,
        system: &Path,
        environment: &dyn Fn(&str) -> Option<OsString>,
    ) -> Self {
        let git = environment("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".config"))
            .join("git");
        Self {
            config: vec![
                system.join("gitconfig"),
                git.join("config"),
                home.join(".gitconfig"),
            ],
            attributes: vec![system.join("gitattributes"), git.join("attributes")],
            ignore: Some(git.join("ignore")),
            environment: ENVIRONMENT
                .iter()
                .find(|(name, _)| environment(name).is_some())
                .map(|&(_, why)| why)
                .or_else(|| counted(environment)),
        }
    }
}

/// The most settings `GIT_CONFIG_COUNT` may give that are read.
const MAX_COUNTED: u32 = 64;

/// Why the settings `GIT_CONFIG_COUNT` gives leave a worktree match
/// undecided, if they do: a count that is not a plain number or is above
/// [`MAX_COUNTED`], a `GIT_CONFIG_KEY_<n>` below it missing or naming no
/// setting, or a key the match honours ([`honoured`]). Only the keys are
/// read, never a `GIT_CONFIG_VALUE_<n>`.
fn counted(environment: &dyn Fn(&str) -> Option<OsString>) -> Option<&'static str> {
    let count = environment("GIT_CONFIG_COUNT")?;
    let count = count.to_str().unwrap_or_default();
    if count.is_empty() || !count.bytes().all(|b| b.is_ascii_digit()) {
        return Some("git configuration given by GIT_CONFIG_COUNT that is not a plain number");
    }
    let Some(count) = count.parse::<u32>().ok().filter(|&n| n <= MAX_COUNTED) else {
        return Some("git configuration given by GIT_CONFIG_COUNT above the settings read");
    };
    for n in 0..count {
        let key = environment(&format!("GIT_CONFIG_KEY_{n}"));
        let Some(section) = key
            .as_ref()
            .and_then(|key| key.to_str())
            .and_then(|key| key.split_once('.'))
            .map(|(section, _)| section.to_ascii_lowercase())
        else {
            return Some("a GIT_CONFIG_KEY that GIT_CONFIG_COUNT names is missing or no setting");
        };
        if honoured(&section) {
            return Some("git configuration given by GIT_CONFIG_COUNT that the match honours");
        }
    }
    None
}

/// Whether a setting of `section`, its value unread, may change what a
/// worktree match reads: the sections a configuration file's check reads
/// (`core`, `extensions`) and those that include other configuration.
fn honoured(section: &str) -> bool {
    section == "core" || section == "extensions" || section.starts_with("include")
}

#[cfg(target_os = "linux")]
const UNDECIDABLE: Error = Error::Unsupported("git configuration setting");

/// The bytes of the user's file at `path`, if it names one that is there.
#[cfg(target_os = "linux")]
fn read(path: Option<&Path>) -> Result<Option<Vec<u8>>, Error> {
    match path {
        Some(path) => read_user_file(path, MAX_RULES_FILE),
        None => Ok(None),
    }
}

/// The ignore patterns of the user's git configuration, once a setting
/// or an attribute under which a worktree match cannot be decided is
/// refused.
///
/// # Errors
///
/// [`Error::Unsupported`] for such a setting or attribute, a setting
/// that names a file among them, or a variable of [`ENVIRONMENT`] set,
/// which it names; the errors of an ignore file and of
/// reading the files.
#[cfg(target_os = "linux")]
pub(crate) fn rules(user: &UserGitConfig) -> Result<Vec<Pattern>, Error> {
    if let Some(why) = user.environment {
        return Err(Error::Unsupported(why));
    }
    for path in &user.config {
        let Some(text) = read_user_file(path, MAX_CONFIG)? else {
            continue;
        };
        let settings = settings(&String::from_utf8_lossy(&text));
        if !settings.iter().all(|(s, k, v)| decidable(s, k, v)) {
            return Err(UNDECIDABLE);
        }
    }
    for path in &user.attributes {
        if let Some(text) = read(Some(path))? {
            attributes::check(&text)?;
        }
    }
    match read(user.ignore.as_deref())? {
        Some(text) => ignore::parse(&text),
        None => Ok(Vec::new()),
    }
}

#[cfg(test)]
#[cfg(target_os = "linux")]
mod tests;
