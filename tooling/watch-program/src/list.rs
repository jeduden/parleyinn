//! The input files of an earlier watched run, read from its
//! file-access report.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;

/// What a restricted check may open: the files and programs a report
/// names.
#[derive(Debug, Deserialize)]
pub struct List {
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
/// check runs on a list that may be short.
pub fn read(path: &Path) -> io::Result<List> {
    let list: List = serde_json::from_slice(&fs::read(path)?)?;
    if list.complete {
        Ok(list)
    } else {
        Err(io::Error::other("the report's tracking was not complete"))
    }
}

#[cfg(test)]
mod tests;
