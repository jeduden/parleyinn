//! The number and the times an entry that stands for many like cases
//! gives (OPS-01).

use serde_json::{Map, Value};

/// The like cases one entry stands for: how many, and when the first and
/// the last one happened, in seconds since the Unix epoch (OPS-01, I6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cases {
    pub number: u64,
    pub first: u64,
    pub last: u64,
}

impl Cases {
    /// The cases `object` gives: `Some(None)` when it holds none of their
    /// fields, and none at all unless it holds all three, a number above
    /// zero and a first time no later than the last.
    pub(super) fn of(object: &Map<String, Value>) -> Option<Option<Self>> {
        let fields = ["cases", "first_time", "last_time"].map(|k| object.get(k));
        if fields.iter().all(Option::is_none) {
            return Some(None);
        }
        let [number, first, last] = fields.map(|f| f.and_then(Value::as_u64));
        let cases = Self {
            number: number?,
            first: first?,
            last: last?,
        };

        (cases.number > 0 && cases.first <= cases.last).then_some(Some(cases))
    }
}

#[cfg(test)]
mod tests;
