//! How a purge's entry names what it erased, how the purge came to it and
//! what stands behind it: never text a caller could smuggle in (ADM-07,
//! SEC-31).

use super::{fixed, shown};

/// What a purge erased, as one entry names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Erased<'a> {
    /// The content of the events of this range.
    Range(&'a str),
    /// `count` of `what` that lies in no range, such as prompt
    /// commitments.
    Count { count: u64, what: &'a str },
}

impl std::fmt::Display for Erased<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Range(range) => f.write_str(shown(range)),
            Self::Count { count, what } => write!(f, "{count} {}", fixed(what)),
        }
    }
}

/// How a purge came to a range no one named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chosen<'a> {
    /// This scope selected it.
    Scope(&'a str),
    /// Its events hold a copy of an event the purge erased, which this
    /// scope selected if no one named that event's range.
    Copy(Option<&'a str>),
}

impl std::fmt::Display for Chosen<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scope(scope) => write!(f, ", selected by {}", selector(scope)),
            Self::Copy(None) => f.write_str(", as a copy of a purged event"),
            Self::Copy(Some(scope)) => {
                write!(
                    f,
                    ", as a copy of a purged event {} selected",
                    selector(scope)
                )
            }
        }
    }
}

/// The scope that selected a purge's ranges, as an entry may hold it:
/// never text a selector cannot spell.
fn selector(scope: &str) -> &str {
    let plain = !scope.is_empty()
        && scope.len() <= 220
        && scope
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " _.:*-/+".contains(c));
    if plain {
        scope
    } else {
        "a scope no selector spells"
    }
}

/// The acts or policies `behind` a purge, how the purge came to what it
/// erased, then which purge of the store it is, for one with a `number`.
pub(super) fn behind_it(
    behind: &[&str],
    chosen: Option<Chosen<'_>>,
    number: Option<u64>,
) -> String {
    let behind: Vec<&str> = behind.iter().map(|key| shown(key)).collect();
    let chosen = chosen.map(|c| c.to_string()).unwrap_or_default();
    let number = number.map(numbered).unwrap_or_default();

    format!("{}{chosen}{number}", behind.join(", "))
}

/// How an entry names purge `number` of the store.
pub(super) fn numbered(number: u64) -> String {
    format!(", as the store's purge {number}")
}

#[cfg(test)]
mod tests;
