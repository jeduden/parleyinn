//! The files of an earlier watched run's input list, read from its
//! file-access report.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;

/// The files and programs a report names. Only those it holds a digest
/// of are on the input list: `null` in place of a digest says that
/// nothing compares the contents.
#[derive(Debug, Deserialize)]
pub struct ReportedFiles {
    /// Each file opened, with its digest: `null` for a name of the
    /// running system, whatever file it leads to.
    pub opened: BTreeMap<String, Option<String>>,
    pub programs: BTreeMap<String, Needed>,
    complete: bool,
}

/// A program the check started, with what the kernel opened for it.
#[derive(Debug, Deserialize)]
pub struct Needed {
    /// The program's digest: `null` when the check made it itself.
    pub sha256: Option<String>,
    pub interpreter: Option<String>,
    pub loader: Option<String>,
}

/// Reads the report at `path`. One that is not a whole report of a
/// watched run whose tracking was complete is an error, so that no
/// check runs on an input list that may be short.
pub fn read(path: &Path) -> io::Result<ReportedFiles> {
    let files: ReportedFiles = serde_json::from_slice(&fs::read(path)?)?;
    if files.complete {
        Ok(files)
    } else {
        Err(io::Error::other("the report's tracking was not complete"))
    }
}

#[cfg(test)]
mod tests;
