//! The store's files: whole-file writes two processes can share, and
//! reads that tell a corrupt entry from a missing one.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;

use crate::Error;

/// What opens the name of a file still being written.
const TEMPORARY: &str = ".tmp-";

/// An entry of the store, as read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Read<T> {
    Found(T),
    Missing,
    /// It cannot be read or does not parse, so it answers nothing.
    Corrupt,
}

/// Writes `bytes` to `path` through a temporary file and a rename, so a
/// reader sees the old file or the new one, never a part.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let folder = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder).map_err(Error::at(folder))?;
    let (temporary, mut file) = create_temporary(folder).map_err(Error::at(folder))?;
    let written = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        // The write's own error is the one to report; a temporary left
        // behind is never read.
        let _ = fs::remove_file(&temporary);
    }
    written.map_err(Error::at(path))
}

/// A new file in `folder` under a name no other writer holds.
fn create_temporary(folder: &Path) -> io::Result<(PathBuf, File)> {
    let mut number: u64 = 0;
    loop {
        let path = folder.join(format!("{TEMPORARY}{}-{number}", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

/// Reads the JSON entry at `path`.
pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> Read<T> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_or(Read::Corrupt, Read::Found),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Read::Missing,
        Err(_) => Read::Corrupt,
    }
}

/// The finished files in `folder`, sorted; none where there is no
/// folder.
pub(crate) fn entries(folder: &Path) -> Result<Vec<PathBuf>, Error> {
    let listing = match fs::read_dir(folder) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(Error::at(folder)(error)),
    };
    let mut paths = Vec::new();
    for entry in listing {
        let entry = entry.map_err(Error::at(folder))?;
        if !entry.file_name().to_string_lossy().starts_with(TEMPORARY) {
            paths.push(entry.path());
        }
    }
    paths.sort();
    Ok(paths)
}

/// Removes the file at `path`; one already gone is removed.
pub(crate) fn remove(path: &Path) -> Result<(), Error> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(Error::at(path)(error)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
