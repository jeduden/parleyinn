//! Facts, the input lists made of them, and the finder that reads
//! them again.

use std::collections::BTreeSet;
use std::io;

use serde::{Deserialize, Serialize};

use crate::Digest;

/// The value of a name that was looked up and not found.
pub const ABSENT: &str = "absent";

/// What a fact is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    /// An opened file, valued by the digest of its contents.
    File,
    /// A started program, valued by the digest of its contents.
    Program,
    /// A name looked up or probed, valued by what was found.
    Name,
    /// A listed folder, valued by its listed names.
    Folder,
    /// An environment variable the check was given.
    Environment,
    /// The check's command.
    Command,
}

/// One thing a check found.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Fact {
    pub kind: Kind,
    pub name: String,
    pub value: String,
}

/// Answers what is found now where a check found its facts.
pub trait Finder {
    /// The value found for `name`, [`ABSENT`] where there is none.
    ///
    /// # Errors
    ///
    /// Fails when what is there cannot be read.
    fn found(&self, kind: Kind, name: &str) -> io::Result<String>;
}

/// What an input list names: its facts without their values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Names(BTreeSet<(Kind, String)>);

impl Names {
    /// The digest of the sorted names.
    #[must_use]
    pub fn digest(&self) -> Digest {
        let mut bytes = Vec::new();
        push_count(&mut bytes, self.0.len());
        for (kind, name) in &self.0 {
            push_kind(&mut bytes, *kind);
            push_text(&mut bytes, name);
        }
        Digest::of(&bytes)
    }
}

/// The facts a check's pass rests on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputList(BTreeSet<Fact>);

impl FromIterator<Fact> for InputList {
    fn from_iter<I: IntoIterator<Item = Fact>>(facts: I) -> Self {
        Self(facts.into_iter().collect())
    }
}

impl InputList {
    /// The facts in sorted order.
    pub fn facts(&self) -> impl Iterator<Item = &Fact> {
        self.0.iter()
    }

    /// The digest of the facts, each part length-prefixed.
    #[must_use]
    pub fn digest(&self) -> Digest {
        let mut bytes = Vec::new();
        push_count(&mut bytes, self.0.len());
        for fact in &self.0 {
            push_kind(&mut bytes, fact.kind);
            push_text(&mut bytes, &fact.name);
            push_text(&mut bytes, &fact.value);
        }
        Digest::of(&bytes)
    }

    /// What the list names.
    #[must_use]
    pub fn names(&self) -> Names {
        Names(self.0.iter().map(|f| (f.kind, f.name.clone())).collect())
    }

    /// The list `finder` gives now for `names`.
    ///
    /// # Errors
    ///
    /// Fails when what a fact names cannot be read.
    pub fn found(names: &Names, finder: &dyn Finder) -> io::Result<Self> {
        names
            .0
            .iter()
            .map(|(kind, name)| {
                Ok(Fact {
                    kind: *kind,
                    name: name.clone(),
                    value: finder.found(*kind, name)?,
                })
            })
            .collect()
    }

    /// Whether every fact holds as `finder` finds it.
    ///
    /// # Errors
    ///
    /// Fails when what a fact names cannot be read.
    pub fn holds(&self, finder: &dyn Finder) -> io::Result<bool> {
        Ok(Self::found(&self.names(), finder)? == *self)
    }

    /// Whether `now` differs from this list, and only in the contents of
    /// files that are there in both.
    #[must_use]
    pub(crate) fn differs_in_contents_only(&self, now: &Self) -> bool {
        let contents = |was: &Fact, is: &Fact| {
            was.kind == Kind::File && was.value != ABSENT && is.value != ABSENT
        };
        self != now
            && self.names() == now.names()
            && self.0.len() == now.0.len()
            && self
                .0
                .iter()
                .zip(&now.0)
                .all(|(was, is)| was == is || contents(was, is))
    }
}

fn push_count(bytes: &mut Vec<u8>, count: usize) {
    bytes.extend((count as u64).to_be_bytes());
}

fn push_kind(bytes: &mut Vec<u8>, kind: Kind) {
    bytes.push(kind as u8);
}

fn push_text(bytes: &mut Vec<u8>, text: &str) {
    push_count(bytes, text.len());
    bytes.extend(text.as_bytes());
}

#[cfg(test)]
mod tests;
