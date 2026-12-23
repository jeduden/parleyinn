//! What is kept for one check: every pass, every remembered failure and
//! at most [`LISTS`] input lists, one for each set of names, each in a
//! file named by a digest of what it holds.

use std::cmp::Reverse;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::files::{Read, entries, read, remove, write};
use crate::{Digest, Error, InputList};

/// The input lists kept for a check (ENG-48).
pub(crate) const LISTS: usize = 8;

/// A check's pass: the run it came from, the tree it ran on and the
/// input list it rests on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pass {
    pub run: String,
    pub tree: String,
    pub input_list: Digest,
    pub facts: InputList,
}

/// A kept input list and when it was last used, counted, not clocked.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Slot {
    used: u64,
    pub(crate) list: InputList,
}

/// The entries of a folder: those read, and how many could not be.
#[derive(Debug)]
pub(crate) struct Entries<T> {
    pub(crate) found: Vec<T>,
    pub(crate) corrupt: usize,
}

/// Reads the entry at `path`, corrupt unless its file is named by the
/// digest `name` gives for it.
fn read_named<T: DeserializeOwned>(path: &Path, name: impl Fn(&T) -> Option<Digest>) -> Read<T> {
    let file = path.file_name().and_then(|n| n.to_str());
    match read(path) {
        Read::Found(entry) if name(&entry).map(|d| d.to_string()).as_deref() == file => {
            Read::Found(entry)
        }
        Read::Found(_) => Read::Corrupt,
        other => other,
    }
}

fn read_all<T: DeserializeOwned>(
    folder: &Path,
    name: impl Fn(&T) -> Option<Digest>,
) -> Result<Entries<T>, Error> {
    let mut all = Entries {
        found: Vec::new(),
        corrupt: 0,
    };
    for path in entries(folder)? {
        match read_named(&path, &name) {
            Read::Found(entry) => all.found.push(entry),
            Read::Corrupt => all.corrupt += 1,
            // Another process removed it since it was listed.
            Read::Missing => {}
        }
    }
    Ok(all)
}

fn write_named<T: Serialize>(folder: &Path, name: Digest, entry: &T) -> Result<(), Error> {
    let path = folder.join(name.to_string());
    let bytes = serde_json::to_vec(entry)
        .map_err(std::io::Error::from)
        .map_err(Error::at(&path))?;
    write(&path, &bytes)
}

/// The kept input lists, the one used last first.
pub(crate) fn read_slots(folder: &Path) -> Result<Entries<Slot>, Error> {
    let mut slots = read_all(folder, |slot: &Slot| Some(slot.list.names().digest()))?;
    slots.found.sort_by_key(|slot| Reverse(slot.used));
    Ok(slots)
}

/// Keeps `list` as the one used last for its set of names, dropping the
/// least recently used beyond [`LISTS`]. A dropped list's passes stay.
pub(crate) fn use_list(folder: &Path, list: &InputList) -> Result<(), Error> {
    let slots = read_slots(folder)?;
    let used = slots.found.first().map_or(0, |slot| slot.used);
    let slot = Slot {
        used: used.saturating_add(1),
        list: list.clone(),
    };
    write_named(folder, list.names().digest(), &slot)?;
    for old in read_slots(folder)?.found.into_iter().skip(LISTS) {
        remove(&folder.join(old.list.names().digest().to_string()))?;
    }
    Ok(())
}

/// The digest a pass's file must have: its input list's, when the pass
/// states it truly.
fn pass_name(pass: &Pass) -> Option<Digest> {
    Some(pass.facts.digest()).filter(|digest| *digest == pass.input_list)
}

pub(crate) fn write_pass(folder: &Path, pass: &Pass) -> Result<(), Error> {
    write_named(folder, pass.input_list, pass)
}

pub(crate) fn read_pass(folder: &Path, input_list: Digest) -> Read<Pass> {
    read_named(&folder.join(input_list.to_string()), pass_name)
}

pub(crate) fn read_passes(folder: &Path) -> Result<Entries<Pass>, Error> {
    read_all(folder, pass_name)
}

pub(crate) fn write_failure(folder: &Path, list: &InputList) -> Result<(), Error> {
    write_named(folder, list.digest(), list)
}

pub(crate) fn read_failures(folder: &Path) -> Result<Entries<InputList>, Error> {
    read_all(folder, |list: &InputList| Some(list.digest()))
}

#[cfg(test)]
mod tests;
