//! The OS user's own git configuration (REC-27). Git reads it for every
//! repository beside the clone's own, so a worktree match must see a
//! setting there that converts content, and the ignore file it names.
//! Its files are the user's, never a clone's: a link to one is followed.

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
    /// The attributes file read when no `core.attributesFile` names one.
    pub attributes: Option<PathBuf>,
    /// The ignore file read when no `core.excludesFile` names one.
    pub ignore: Option<PathBuf>,
    /// The home a setting's path that starts with `~/` is below.
    pub home: Option<PathBuf>,
}

impl UserGit {
    /// What git reads for the OS user whose home is `home`:
    /// `/etc/gitconfig`, then `git/config` in `xdg_config`
    /// (`$XDG_CONFIG_HOME` when it is absolute, else `home/.config`, as
    /// git ignores a relative one), then `home/.gitconfig`, with the
    /// `attributes` and `ignore` files beside that `git/config`.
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
            attributes: Some(git.join("attributes")),
            ignore: Some(git.join("ignore")),
            home: Some(home.to_path_buf()),
        }
    }
}

#[cfg(target_os = "linux")]
const UNDECIDABLE: Error = Error::Unsupported("git configuration setting");

/// The path a setting names: an absolute one, or one below `home` that
/// starts with `~/`. Any other is refused, never guessed.
#[cfg(target_os = "linux")]
fn path_of(value: &str, home: Option<&Path>) -> Result<PathBuf, Error> {
    if let Some(rest) = value.strip_prefix("~/") {
        return home.map(|home| home.join(rest)).ok_or(UNDECIDABLE);
    }
    let path = PathBuf::from(value);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(UNDECIDABLE)
    }
}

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
/// [`Error::Unsupported`] for such a setting or attribute, or a path one
/// names that is neither absolute nor below the home; the errors of an
/// ignore file and of reading the files.
#[cfg(target_os = "linux")]
pub(crate) fn rules(user: &UserGit) -> Result<Vec<Pattern>, Error> {
    let mut attributes = user.attributes.clone();
    let mut excludes = user.ignore.clone();
    for path in &user.config {
        let Some(text) = read_user_file(path, MAX_CONFIG)? else {
            continue;
        };
        for (section, key, value) in settings(&String::from_utf8_lossy(&text)) {
            let home = user.home.as_deref();
            match (section.as_str(), key.as_str()) {
                ("core", "excludesfile") => excludes = Some(path_of(&value, home)?),
                ("core", "attributesfile") => attributes = Some(path_of(&value, home)?),
                _ if !decidable(&section, &key, &value) => return Err(UNDECIDABLE),
                _ => {}
            }
        }
    }
    if let Some(text) = read(attributes.as_deref())? {
        attributes::check(&text)?;
    }
    match read(excludes.as_deref())? {
        Some(text) => ignore::parse(&text),
        None => Ok(Vec::new()),
    }
}

#[cfg(test)]
#[cfg(target_os = "linux")]
mod tests;
