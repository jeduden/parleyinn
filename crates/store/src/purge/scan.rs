//! What a purge reads to find the copies of what it erases (SEC-31):
//! the events of some kinds whose content holds a needle, in every
//! writer. A row's content is searched where it lies, so only the events
//! that hold the needle, and those whose content went to the payload
//! store, are read whole. A [`Scan`] knows how far it read, so a purge
//! planned from it can tell, inside its own transaction, whether another
//! command recorded such an event since.

use std::collections::BTreeMap;

use record::event::{EventKind, Provenance};
use record::id::{Address, WriterId};
use rusqlite::{Connection, Row, ToSql};
use serde_json::Value;

use super::{Unread, text_of};
use crate::payload::Payloads;
use crate::{Store, StoreError, segment, seq_of};

/// A scan for the events of some kinds whose content holds a needle, and
/// how far it has read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    kinds: Vec<EventKind>,
    /// The needle as a stored content's encoding writes it.
    needle: String,
    /// The row id of the newest event the store held when it last read.
    read: i64,
}

impl Scan {
    /// A scan for the events of `kinds` whose content holds `needle` in a
    /// text, that has read nothing yet.
    #[must_use]
    pub fn new(kinds: &[EventKind], needle: &str) -> Self {
        let quoted = Value::from(needle).to_string();
        let encoded = quoted.get(1..quoted.len() - 1).unwrap_or_default();

        Self {
            kinds: kinds.to_vec(),
            needle: encoded.to_owned(),
            read: 0,
        }
    }

    /// The query for the rows it has not read that hold the needle, or
    /// whose content went to the payload store, with what it binds.
    fn query(&self) -> (String, Vec<Box<dyn ToSql>>) {
        let kinds = vec!["?"; self.kinds.len()].join(", ");
        let sql = format!(
            "SELECT writer, seq, content, payload, rowid, provenance FROM events
             WHERE rowid > ? AND kind IN ({kinds})
             AND (payload IS NOT NULL OR instr(content, ?) > 0) ORDER BY rowid"
        );
        let mut bound: Vec<Box<dyn ToSql>> = vec![Box::new(self.read)];
        for kind in &self.kinds {
            bound.push(Box::new(kind.as_str()));
        }
        bound.push(Box::new(self.needle.clone()));

        (sql, bound)
    }

    /// Hands `visit` each event it looks for past where it last read, as
    /// [`Store::scan`] does; returns those neither could read to tell.
    fn walk(
        &self,
        conn: &Connection,
        payloads: &Payloads,
        visit: &mut dyn FnMut(Address, &Provenance, &Value) -> bool,
    ) -> Result<Unread, StoreError> {
        let (sql, bound) = self.query();
        let mut statement = conn.prepare(&sql)?;
        let mut rows = statement.query(rusqlite::params_from_iter(bound))?;
        let mut ends = BTreeMap::new();
        let mut unread = Unread::new();
        while let Some(row) = rows.next()? {
            match self.found(conn, payloads, row, &mut ends)? {
                Found::Holds(address, class, content) if visit(address, &class, &content) => {}
                Found::Lacks => {}
                Found::Holds(..) | Found::Unread => {
                    unread.insert(row.get(4)?);
                }
            }
        }

        Ok(unread)
    }

    /// Whether the store gained, since it last read, an event it looks
    /// for or one it cannot read to tell.
    pub(super) fn overtaken(
        &self,
        conn: &Connection,
        payloads: &Payloads,
    ) -> Result<bool, StoreError> {
        let mut gained = false;
        let unread = self.walk(conn, payloads, &mut |_, _, _| {
            gained = true;
            true
        })?;

        Ok(gained || !unread.is_empty())
    }

    /// What the event in `row` holds. `ends` keeps the seq each writer's
    /// first segment of an unsupported version starts at.
    fn found(
        &self,
        conn: &Connection,
        payloads: &Payloads,
        row: &Row<'_>,
        ends: &mut BTreeMap<WriterId, i64>,
    ) -> Result<Found, StoreError> {
        // A column that does not convert is a damaged row, never a
        // failure of SQLite: that one ends the walk over the rows.
        let (writer, seq) = (row.get::<_, String>(0), row.get::<_, i64>(1));
        let Some(address) = writer
            .ok()
            .and_then(|w| WriterId::parse(&w).ok())
            .zip(seq.ok().and_then(seq_of))
            .map(|(writer, seq)| Address::new(writer, seq))
        else {
            return Ok(Found::Unread);
        };
        let end = match ends.get(&address.writer) {
            Some(end) => *end,
            None => {
                let end = match segment::unsupported(conn, address.writer)? {
                    None => i64::MAX,
                    Some(Ok(segment)) => crate::sql(segment.first),
                    Some(Err(_)) => 0,
                };
                ends.insert(address.writer, end);
                end
            }
        };
        if crate::sql(address.seq) >= end {
            return Ok(Found::Unread);
        }
        let text = text_of(payloads, row.get(2), row.get(3));
        if text
            .as_ref()
            .is_some_and(|text| !text.contains(&self.needle))
        {
            return Ok(Found::Lacks);
        }
        let class = row.get::<_, String>(5).ok();
        let class = class.and_then(|name| Provenance::parse(&name));
        let content = text.and_then(|text| serde_json::from_str(&text).ok());

        Ok(class
            .zip(content)
            .map_or(Found::Unread, |(class, c)| Found::Holds(address, class, c)))
    }
}

/// The row id of the newest event; 0 for none.
pub(super) fn newest(conn: &Connection) -> Result<i64, StoreError> {
    let query = "SELECT coalesce(max(rowid), 0) FROM events";

    Ok(conn.query_row(query, [], |r| r.get(0))?)
}

/// What a scan makes of one row.
enum Found {
    Holds(Address, Provenance, Value),
    Lacks,
    /// It cannot be read to tell.
    Unread,
}

impl Store {
    /// Reads `scan` on from where it stopped to the newest event there
    /// is, handing `visit` each event that holds its needle, with its
    /// class and content, in the order they were recorded; returns the
    /// events it could not read to tell: each whose row or payload is
    /// damaged, and each in a segment of an unsupported format version
    /// (REC-21), and each `visit` says, by `false`, that it could not
    /// read. An event a purge erased holds nothing.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn scan(
        &self,
        scan: &mut Scan,
        visit: &mut dyn FnMut(Address, &Provenance, &Value) -> bool,
    ) -> Result<Unread, StoreError> {
        let newest = newest(&self.conn)?;
        let unread = scan.walk(&self.conn, &self.payloads, visit)?;
        scan.read = newest;

        Ok(unread)
    }
}

#[cfg(test)]
mod tests;
