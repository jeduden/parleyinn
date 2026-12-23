//! The files of an earlier watched run's input list, read from its
//! file-access report.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;

/// What a restricted check may open: the files and programs a report
/// names.
#[derive(Debug, Deserialize)]
pub struct ReportedFiles {
    pub opened: BTreeMap<String, Option<String>>,
    pub programs: BTreeMap<String, Needed>,
    complete: bool,
}

/// What the kernel opens to start a program.
#[derive(Debug, Deserialize)]
pub struct Needed {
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
