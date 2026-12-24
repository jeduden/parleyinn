//! What a run's join reads of the store (LANE-23): the runs of a harness
//! session, the seats outside the personal room, and the events recorded
//! since a reader last looked, from which the MCP server learns of a new
//! ask.

use super::*;

/// How far a reader has read the store's events, in the order the store
/// recorded them, whichever writer recorded each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedTo(i64);

/// The events of one kind recorded past one mark and up to another. A
/// writer's row takes the next row id and none is ever deleted, so a
/// later transaction's rows lie past every earlier one's.
const RECORDED: &str = "SELECT writer, seq, content FROM events
    WHERE rowid > ?1 AND rowid <= ?2 AND kind = ?3 AND content IS NOT NULL ORDER BY rowid";

impl Store {
    /// The ingested runs of the harness session `harness_session`, its
    /// main run's and its subagents', in the order they were kept: one
    /// for each writer a run has.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a row does not parse.
    pub fn runs_of(&self, harness_session: &str) -> Result<Vec<IngestedRun>, StoreError> {
        source::runs(
            &self.conn,
            "WHERE harness_session = ?1 AND ?2 = ''",
            harness_session,
            "",
        )
    }

    /// Every seat in a room other than `room`, by writer id.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a row does not parse.
    pub fn seats_outside(&self, room: RoomId) -> Result<Vec<StoredSeat>, StoreError> {
        self.seat_rows("WHERE room != ?1", &room.to_string())
    }

    /// The mark past every event recorded so far.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn recorded_to(&self) -> Result<RecordedTo, StoreError> {
        let newest = "SELECT coalesce(max(rowid), 0) FROM events";

        Ok(RecordedTo(self.conn.query_row(newest, [], |r| r.get(0))?))
    }

    /// The events of kind `kind` recorded past `mark`, each with its
    /// content, in the order the store recorded them, and the mark past
    /// all it looked at. One a purge erased is left out.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a row does not parse.
    pub fn recorded_past(
        &self,
        mark: RecordedTo,
        kind: EventKind,
    ) -> Result<(Vec<(Address, Value)>, RecordedTo), StoreError> {
        let to = self.recorded_to()?;
        let mut statement = self.conn.prepare(RECORDED)?;
        let rows = statement.query_map(params![mark.0, to.0, kind.as_str()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (writer, seq, content) = row?;
            let address = WriterId::parse(&writer)
                .ok()
                .zip(seq_of(seq))
                .map(|(writer, seq)| Address::new(writer, seq));
            let corrupt = || StoreError::Corrupt {
                address,
                what: format!("a recorded {} event", kind.as_str()),
            };
            let content = serde_json::from_str(&content).map_err(|_| corrupt())?;
            found.push((address.ok_or_else(corrupt)?, content));
        }

        Ok((found, to))
    }
}

#[cfg(test)]
mod tests;
