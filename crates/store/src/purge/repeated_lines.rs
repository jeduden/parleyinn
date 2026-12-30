//! The other events holding a line a purge erases (SEC-31): one line can
//! be recorded whole more than once under one harness `uuid`, as a live
//! harness fork repeats it, as a held fork's is released, or as its
//! transcript is rewritten (REC-04, REC-07). Each keeps its place, by
//! which the others in its transcript directory are found. A `uuid` alone
//! does not make two lines one: a caller compares what they hold.

use record::event::EventKind;
use record::id::Address;
use rusqlite::{Connection, params};
use serde_json::Value;

use super::ends::Ends;
use super::{Erase, Unread, text_of};
use crate::{Store, StoreError, sql};

/// The kinds of event that hold a line whole; a repeat reference holds
/// only the address of one.
const LINES: [EventKind; 2] = [EventKind::TranscriptLine, EventKind::UnparsedLine];

/// Each line of a range with each other of its `uuid` in its transcript
/// directory: one probe of the `uuid` index for each line of the range.
const REPEATED: &str = "SELECT e.rowid, e.writer, e.seq, e.content, e.payload,
        o.rowid, o.writer, o.seq, o.content, o.payload
    FROM events e
    CROSS JOIN transcript_places p ON p.event = e.rowid
    CROSS JOIN transcript_sources s ON s.id = p.source
    CROSS JOIN transcript_places q ON q.uuid = p.uuid AND q.event != p.event
    CROSS JOIN transcript_sources t ON t.id = q.source AND t.directory = s.directory
    CROSS JOIN events o ON o.rowid = q.event
    WHERE e.writer = ?1 AND e.seq BETWEEN ?2 AND ?3
        AND e.kind IN (?4, ?5) AND o.kind IN (?4, ?5)";

/// Each line past a row id, with each other of its `uuid`: one probe of
/// the `uuid` index for each line recorded since.
const RECORDED_SINCE: &str = "SELECT o.writer, o.seq, e.writer, e.seq
    FROM transcript_places q
    CROSS JOIN events o ON o.rowid = q.event
    CROSS JOIN transcript_sources t ON t.id = q.source
    CROSS JOIN transcript_places p ON p.uuid = q.uuid AND p.event != q.event
    CROSS JOIN transcript_sources s ON s.id = p.source AND s.directory = t.directory
    CROSS JOIN events e ON e.rowid = p.event
    WHERE q.event > ?1 AND o.kind IN (?2, ?3) AND e.kind IN (?2, ?3)";

/// What is told of a line of a range and another event's, each by its
/// address with its content: whether the two could be compared.
pub type UnderOneUuid<'a> = dyn FnMut((Address, &Value), (Address, &Value)) -> bool + 'a;

impl Store {
    /// Hands `visit` each line of `range` with each other event, in any
    /// writer, holding a line of its `uuid` in its transcript directory,
    /// but for those `goes` says a purge takes already, which are not
    /// read. Returns the events that could not be read to tell what they
    /// hold: a damaged one, one in a segment of an unsupported format
    /// version (REC-21), and each other event `visit` says, by `false`,
    /// that it could not compare.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn repeated_lines(
        &self,
        range: &Erase,
        goes: &dyn Fn(Address) -> bool,
        visit: &mut UnderOneUuid<'_>,
    ) -> Result<Unread, StoreError> {
        let mut unread = Unread::new();
        let mut ends = Ends::default();
        let mut statement = self.conn.prepare(REPEATED)?;
        let [read, unparsed] = LINES.map(EventKind::as_str);
        let writer = range.writer.to_string();
        let bound = params![writer, sql(range.first), sql(range.last), read, unparsed];
        let mut rows = statement.query(bound)?;
        // The line of the range last read, which each of its others follows.
        let mut line: Option<(i64, Option<(Address, Value)>)> = None;
        while let Some(row) = rows.next()? {
            let other = ends.supported(&self.conn, row.get(6), row.get(7))?;
            if other.is_some_and(goes) {
                continue;
            }
            let content = |at| {
                let text = text_of(&self.payloads, row.get(at), row.get(at + 1))?;
                serde_json::from_str::<Value>(&text).ok()
            };
            let id: i64 = row.get(0)?;
            if line.as_ref().is_none_or(|(held, _)| *held != id) {
                let address = ends.supported(&self.conn, row.get(1), row.get(2))?;
                line = Some((id, address.zip(content(3))));
            }
            let Some((_, Some((address, held)))) = &line else {
                unread.insert(id);
                continue;
            };
            let told = other
                .zip(content(8))
                .is_some_and(|(other, found)| visit((*address, held), (other, &found)));
            if !told {
                unread.insert(row.get(5)?);
            }
        }

        Ok(unread)
    }
}

/// Whether `conn` gained, past the row id `read`, a line under the `uuid`
/// of one in `ranges` that lies in none of them, or one it cannot tell
/// that of: a purge of `ranges` may leave a copy.
pub(super) fn recorded_since(
    conn: &Connection,
    read: i64,
    ranges: &[Erase],
) -> Result<bool, StoreError> {
    let mut ends = Ends::default();
    let mut statement = conn.prepare(RECORDED_SINCE)?;
    let [line, unparsed] = LINES.map(EventKind::as_str);
    let mut rows = statement.query(params![read, line, unparsed])?;
    let purged = |address: Address| ranges.iter().any(|range| range.holds(address));
    while let Some(row) = rows.next()? {
        let new = ends.supported(conn, row.get(0), row.get(1))?;
        let old = ends.supported(conn, row.get(2), row.get(3))?;
        if old.is_none_or(purged) && !new.is_some_and(purged) {
            return Ok(true);
        }
    }

    Ok(false)
}

#[cfg(test)]
mod tests;
