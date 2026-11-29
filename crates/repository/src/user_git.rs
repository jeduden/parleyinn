//! The OS user's own git configuration (REC-27). Git reads it for every
//! repository beside the clone's own, so a worktree match must see a
//! setting there that converts content, and its ignore rules.
//! Its files are the user's, never a clone's: a link to one is followed.
//! Only the files at git's fixed places are read. A path a setting names,
//! `core.excludesFile` or `core.attributesFile`, is received from
//! configuration and lies outside every root SEC-18 allows, so it is
//! refused and the match is unknown.

use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
use crate::{
    Error, attributes,
    fsio::read_user_file,
    ignore::{self, Pattern},
    repo::{MAX_CONFIG, decidable, settings},
    worktree::MAX_RULES_FILE,
};

/// Where the OS user's own git configuration is, outside any clone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserGit {
    /// The configuration files, in the order git reads them; one that is
    /// not there is skipped.
    pub config: Vec<PathBuf>,
    /// The attributes files git reads by default, the system's first;
    /// one that is not there is skipped.
    pub attributes: Vec<PathBuf>,
    /// The ignore file git reads by default.
    pub ignore: Option<PathBuf>,
}

impl UserGit {
    /// What git installed under `/usr` reads for the OS user whose home
    /// is `home`: `/etc/gitconfig`, then `git/config` in `xdg_config`
    /// (`$XDG_CONFIG_HOME` when it is absolute, else `home/.config`, as
    /// git ignores a relative one), then `home/.gitconfig`; the
    /// attributes of `/etc/gitattributes`, then of the `attributes` file
    /// beside that `git/config`, and the `ignore` file there.
    #[must_use]
    pub fn standard(home: &Path, xdg_config: Option<&Path>) -> Self {
        let git = xdg_config
            .filter(|path| path.is_absolute())
            .map_or_else(|| home.join(".config"), Path::to_path_buf)
            .join("git");
        Self {
            config: vec![
                PathBuf::from("/etc/gitconfig"),
                git.join("config"),
                home.join(".gitconfig"),
            ],
            attributes: vec![PathBuf::from("/etc/gitattributes"), git.join("attributes")],
            ignore: Some(git.join("ignore")),
        }
    }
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
/// that names a file among them; the errors of an ignore file and of
/// reading the files.
#[cfg(target_os = "linux")]
pub(crate) fn rules(user: &UserGit) -> Result<Vec<Pattern>, Error> {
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
