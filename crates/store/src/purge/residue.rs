//! The residue of a pending purge (SEC-31): what its transaction erased
//! from the record and its finishing steps have still to clear from the
//! store's files, each named by address, never by content.

use std::fmt;

use record::id::{Address, Seq, WriterId};

use super::{INDEX, PAYLOAD, VACUUM, has_journal, journalled, parse_range};
use crate::{Store, StoreError};

/// What a purge has still to clear from the store's files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Residue {
    /// The search index entries of a range's events.
    Index {
        writer: WriterId,
        first: Seq,
        last: Seq,
    },
    /// The payload of the event at an address; none for one that no
    /// event references.
    Payload(Option<Address>),
    /// What the pages both files freed, and their logs, still hold.
    FreePages,
}

impl Residue {
    /// What is left, in fixed text; [`at`](Self::at) says of which events.
    #[must_use]
    pub fn what(&self) -> &'static str {
        match self {
            Self::Index { .. } => "the search index entries of",
            Self::Payload(Some(_)) => "the payload of",
            Self::Payload(None) => "a payload no event references",
            Self::FreePages => "free pages and write-ahead log frames of the store's files",
        }
    }

    /// The range or the address whose residue it is, if one is known.
    #[must_use]
    pub fn at(&self) -> Option<String> {
        match self {
            Self::Index {
                writer,
                first,
                last,
            } => Some(format!("{writer}:{first}-{last}")),
            Self::Payload(address) => address.map(|a| a.to_string()),
            Self::FreePages => None,
        }
    }
}

impl fmt::Display for Residue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.what())?;

        self.at().map_or(Ok(()), |at| write!(f, " {at}"))
    }
}

impl Store {
    /// The residue of each pending purge: the search index entries of
    /// its ranges in writer and seq order, its payloads, then the free
    /// pages. None once it finished.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a journalled range does not parse: that is
    /// the journal damaged, never a purge that finished (I6).
    pub fn residue(&self) -> Result<Vec<Residue>, StoreError> {
        if !has_journal(&self.conn)? {
            return Ok(Vec::new());
        }
        let journal = journalled(&self.conn, INDEX)?;
        let mut ranges = journal
            .iter()
            .map(|(_, target)| parse_range(target).ok_or_else(|| damaged(target)))
            .collect::<Result<Vec<_>, _>>()?;
        ranges.sort_by_key(|(writer, first, last)| (writer.to_string(), *first, *last));
        let ranges = ranges
            .into_iter()
            .map(|(writer, first, last)| Residue::Index {
                writer,
                first,
                last,
            });
        let payloads = journalled(&self.conn, PAYLOAD)?;
        let payloads = payloads
            .iter()
            .map(|(_, target)| Residue::Payload(payload_of(target).1));
        let pages = journalled(&self.conn, VACUUM)?;
        let pages = pages.iter().map(|_| Residue::FreePages);

        Ok(ranges.chain(payloads).chain(pages).collect())
    }
}

/// The failure of a journal whose `target` names no range.
fn damaged(target: &str) -> StoreError {
    StoreError::Corrupt {
        address: None,
        what: format!("journalled range of a pending purge {target:?}"),
    }
}

/// How the journal names the payload `name` of the event at `address`.
pub(super) fn payload_target(name: &str, address: Address) -> String {
    format!("{name} {address}")
}

/// The payload a journalled `target` names, and the address of its event
/// when an event referenced it.
pub(super) fn payload_of(target: &str) -> (&str, Option<Address>) {
    match target.split_once(' ') {
        Some((name, address)) if crate::payload::is_name(name) => {
            (name, Address::parse(address).ok().map(|(a, _)| a))
        }
        _ => (target, None),
    }
}

#[cfg(test)]
mod tests;
