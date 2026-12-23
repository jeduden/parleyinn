//! The store's errors, each keeping its cause.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// Why the store could not answer. A check it cannot answer runs
/// watched.
#[derive(Debug)]
pub enum Error {
    /// A file or folder of the store could not be used.
    Store { path: PathBuf, source: io::Error },
    /// The tree could not be read.
    Tree(io::Error),
}

impl Error {
    /// The store error at `path`.
    pub(crate) fn at(path: &Path) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Store {
            path: path.to_owned(),
            source,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store { path, source } => write!(f, "cannot use {}: {source}", path.display()),
            Self::Tree(source) => write!(f, "cannot read the tree: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store { source, .. } | Self::Tree(source) => Some(source),
        }
    }
}

#[cfg(test)]
mod tests;
