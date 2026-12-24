//! Which heads of the other writers' logs a new event cites (REC-10).

use record::digest::RecordDigest;
use record::header::SeenHead;
use record::id::{Address, WriterId};
use rusqlite::Connection;

use crate::{StoreError, seq_of};

/// Every other writer's newest event, of a writer whose seat is in
/// `writer`'s room, that no event cites yet: one that is cited comes
/// before an event the new one follows, so the new one follows it
/// uncited. The events this store appends so cite each event at most
/// once, however many writers the room has. A writer never cites a head of another room, so no
/// room's record names another's writers, and a node holding one room
/// verifies its heads.
pub(crate) fn to_cite(conn: &Connection, writer: WriterId) -> Result<Vec<SeenHead>, StoreError> {
    let mut statement = conn.prepare(
        "SELECT e.writer, e.seq, e.hash FROM events e
         JOIN (SELECT writer, max(seq) AS seq FROM events WHERE writer != ?1 GROUP BY writer) n
           ON e.writer = n.writer AND e.seq = n.seq
         WHERE (SELECT room FROM seats s WHERE s.writer = e.writer)
               IS (SELECT room FROM seats s WHERE s.writer = ?1)
           AND NOT EXISTS (SELECT 1 FROM event_heads h
                           WHERE h.other_writer = e.writer AND h.other_seq = e.seq)
         ORDER BY e.writer",
    )?;
    let rows = statement.query_map([writer.to_string()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    rows.map(|row| {
        let (other, seq, hash) = row?;
        let address = WriterId::parse(&other)
            .ok()
            .zip(seq_of(seq))
            .map(|(w, s)| Address::new(w, s));
        let corrupt = || StoreError::Corrupt {
            address,
            what: "the head it would cite".to_owned(),
        };
        let head = RecordDigest::from_text(&hash).map_err(|error| StoreError::Digest {
            address,
            error: Box::new(error),
        })?;
        Ok(SeenHead::new(address.ok_or_else(corrupt)?, head))
    })
    .collect()
}

#[cfg(test)]
mod tests;
