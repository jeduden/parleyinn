//! What the unit tests share: facts, input lists and a tree in memory.

use std::collections::BTreeMap;
use std::io;

use crate::{ABSENT, Fact, InputList, Kind, Tree};

pub(crate) fn fact(kind: Kind, name: &str, value: &str) -> Fact {
    Fact {
        kind,
        name: name.to_owned(),
        value: value.to_owned(),
    }
}

pub(crate) fn list(facts: &[(Kind, &str, &str)]) -> InputList {
    facts.iter().map(|&(k, n, v)| fact(k, n, v)).collect()
}

/// A tree in memory: a name it does not hold is absent.
pub(crate) struct FakeTree(Option<BTreeMap<(Kind, String), String>>);

impl FakeTree {
    pub(crate) fn new(facts: &[(Kind, &str, &str)]) -> Self {
        let found = facts
            .iter()
            .map(|&(k, n, v)| ((k, n.to_owned()), v.to_owned()));
        Self(Some(found.collect()))
    }

    /// A tree that cannot be read.
    pub(crate) fn broken() -> Self {
        Self(None)
    }
}

impl Tree for FakeTree {
    fn found(&self, kind: Kind, name: &str) -> io::Result<String> {
        let held = self
            .0
            .as_ref()
            .ok_or_else(|| io::Error::other("unreadable"))?;
        let found = held.get(&(kind, name.to_owned()));
        Ok(found.map_or(ABSENT, String::as_str).to_owned())
    }
}
