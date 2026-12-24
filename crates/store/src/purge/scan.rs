//! What a purge reads to find the copies of what it erases (SEC-31):
//! the events of some kinds whose content holds a marker, in every
//! writer. A row's content is searched where it lies, so only the events
//! that hold the marker, and those whose content went to the payload
//! store, are read whole. A [`Scan`] knows how far it read, so a purge
//! planned from it can tell, inside its own transaction, whether another
//! command recorded such an event since.

use std::collections::BTreeMap;

use record::event::EventKind;
use record::id::{Address, WriterId};
use rusqlite::{Connection, Row, ToSql};
use serde_json::Value;

use crate::{Store, StoreError, segment, seq_of};

/// A scan for the events of some kinds whose content holds a marker, and
/// how far it has read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    kinds: Vec<EventKind>,
    /// The marker as a stored content's encoding writes it.
    marker: String,
    /// The row id of the newest event the store held when it last read.
    read: i64,
}

impl Scan {
    /// A scan for the events of `kinds` whose content holds `marker` in
    /// a text, that has read nothing yet.
    #[must_use]
    pub fn new(kinds: &[EventKind], marker: &str) -> Self {
        let quoted = Value::from(marker).to_string();
        let encoded = quoted.get(1..quoted.len() - 1).unwrap_or_default();

        Self {
            kinds: kinds.to_vec(),
            marker: encoded.to_owned(),
            read: 0,
        }
    }

    /// `select` over the rows it has not read that hold the marker, or
    /// whose content went to the payload store, with what it binds.
    fn query(&self, select: &str) -> (String, Vec<Box<dyn ToSql>>) {
        let kinds = vec!["?"; self.kinds.len()].join(", ");
        let sql = format!(
            "{select} FROM events WHERE rowid > ? AND kind IN ({kinds})
             AND (payload IS NOT NULL OR instr(content, ?) > 0)"
        );
        let mut bound: Vec<Box<dyn ToSql>> = vec![Box::new(self.read)];
        for kind in &self.kinds {
            bound.push(Box::new(kind.as_str()));
        }
        bound.push(Box::new(self.marker.clone()));

        (sql, bound)
    }

    /// Whether the store gained an event it would have to read since it
    /// last read: one that holds the marker, or whose content went to
    /// the payload store and so is not searched here.
    pub(super) fn outrun(&self, conn: &Connection) -> Result<bool, StoreError> {
        let (sql, bound) = self.query("SELECT count(*) > 0");

        Ok(conn.query_row(&sql, rusqlite::params_from_iter(bound), |r| r.get(0))?)
    }
}

/// What a scan makes of one row.
enum Found {
    Holds(Address, Value),
    Lacks,
    /// It cannot be read to tell.
    Unread,
}

impl Store {
    /// Reads `scan` on from where it stopped to the newest event there
    /// is, handing `visit` each event that holds its marker, with its
    /// content, in the order they were recorded; returns how many events
    /// of its kinds could not be read to tell: one whose row or payload
    /// is damaged, and each in a segment of an unsupported format
    /// version (REC-21). An event a purge erased holds nothing.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn scan(
        &self,
        scan: &mut Scan,
        visit: &mut dyn FnMut(Address, &Value),
    ) -> Result<u64, StoreError> {
        let newest = self
            .conn
            .query_row("SELECT coalesce(max(rowid), 0) FROM events", [], |r| {
                r.get(0)
            })?;
        let (sql, bound) = scan.query("SELECT writer, seq, content, payload");
        let mut statement = self.conn.prepare(&format!("{sql} ORDER BY rowid"))?;
        let mut rows = statement.query(rusqlite::params_from_iter(bound))?;
        let mut ends = BTreeMap::new();
        let mut unread = 0;
        while let Some(row) = rows.next()? {
            match self.found(row, &scan.marker, &mut ends)? {
                Found::Holds(address, content) => visit(address, &content),
                Found::Lacks => {}
                Found::Unread => unread += 1,
            }
        }
        scan.read = newest;

        Ok(unread)
    }

    /// What the event in `row` holds. `ends` keeps the seq each writer's
    /// first segment of an unsupported version starts at.
    fn found(
        &self,
        row: &Row<'_>,
        marker: &str,
        ends: &mut BTreeMap<WriterId, i64>,
    ) -> Result<Found, StoreError> {
        // A column that does not convert is a damaged row, never a
        // failure of SQLite: that one ends the walk over the rows.
        let columns: rusqlite::Result<(String, i64, Option<String>, Option<String>)> =
            row.try_into();
        let Ok((writer, seq, content, payload)) = columns else {
            return Ok(Found::Unread);
        };
        let Some(address) = WriterId::parse(&writer)
            .ok()
            .zip(seq_of(seq))
            .map(|(writer, seq)| Address::new(writer, seq))
        else {
            return Ok(Found::Unread);
        };
        let end = match ends.get(&address.writer) {
            Some(end) => *end,
            None => {
                let end = match segment::unsupported(&self.conn, address.writer)? {
                    None => i64::MAX,
                    Some(Ok(segment)) => crate::sql(segment.first),
                    Some(Err(_)) => 0,
                };
                ends.insert(address.writer, end);
                end
            }
        };
        if seq >= end {
            return Ok(Found::Unread);
        }
        let text = match payload {
            Some(name) => match self.payloads.read(&name).map(String::from_utf8) {
                Ok(Ok(text)) => text,
                _ => return Ok(Found::Unread),
            },
            None => content.unwrap_or_default(),
        };
        if !text.contains(marker) {
            return Ok(Found::Lacks);
        }

        Ok(match serde_json::from_str(&text) {
            Ok(content) => Found::Holds(address, content),
            Err(_) => Found::Unread,
        })
    }
}

#[cfg(test)]
mod tests;
