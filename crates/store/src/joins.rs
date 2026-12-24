//! What a run's join reads of the store (LANE-23): the runs of a harness
//! session, the seats that joined a room, and the events recorded since a
//! reader last looked, from which the MCP server learns of a new ask.

use super::*;

/// How far a reader has read the store's events, in the order the store
/// recorded them, whichever writer recorded each: by default, none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecordedTo(i64);

/// An event's address and its content, none once a purge erased it.
pub type AddressedContent = (Address, Option<Value>);

/// The events of one kind recorded past one position and up to another. A
/// writer's row takes the next row id and none is ever deleted, so a
/// later transaction's rows lie past every earlier one's.
const RECORDED: &str = "SELECT writer, seq, content FROM events
    WHERE rowid > ?1 AND rowid <= ?2 AND kind = ?3 ORDER BY rowid";

/// The seats whose writer's first event is a join. The cross join keeps
/// the seats outermost, so a seat of the room left out costs no look at
/// its writer's log.
const JOINED: &str = "SELECT s.writer, s.seat, s.room, s.certificate, e.content
    FROM seats s CROSS JOIN events e ON e.writer = s.writer AND e.seq = 1
    WHERE s.room IS NOT ?1 AND e.kind = ?2 ORDER BY s.writer";

impl Store {
    /// The runs ingest recorded of the harness session `harness_session`,
    /// its main run's and its subagents', in the order they were kept: one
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

    /// Every seat that joined its room, its writer's first event a join,
    /// by writer id, each with that join's content: none when it does not
    /// read. The seats of `outside`, when given, are left out.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a seat's row does not parse.
    pub fn joined_seats(
        &self,
        outside: Option<RoomId>,
    ) -> Result<Vec<(StoredSeat, Option<Value>)>, StoreError> {
        let mut statement = self.conn.prepare(JOINED)?;
        let args = params![
            outside.map(|room| room.to_string()),
            EventKind::Join.as_str()
        ];
        let rows = statement.query_map(args, |r| {
            Ok((
                index_and_seats::seat_row(r)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })?;
        rows.map(|row| {
            let (seat, content) = row?;
            let content = content.and_then(|c| serde_json::from_str(&c).ok());
            Ok((seat.parse()?, content))
        })
        .collect()
    }

    /// The position past every event recorded so far.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn recorded_to(&self) -> Result<RecordedTo, StoreError> {
        let newest = "SELECT coalesce(max(rowid), 0) FROM events";

        Ok(RecordedTo(self.conn.query_row(newest, [], |r| r.get(0))?))
    }

    /// The events of kind `kind` recorded past `from`, in the order the
    /// store recorded them, each with its content, none once a purge
    /// erased it, and the position past all it looked at. An event whose
    /// content does not parse is left out.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or an event's address does not parse.
    pub fn recorded_past(
        &self,
        from: RecordedTo,
        kind: EventKind,
    ) -> Result<(Vec<AddressedContent>, RecordedTo), StoreError> {
        let to = self.recorded_to()?;
        let mut statement = self.conn.prepare(RECORDED)?;
        let rows = statement.query_map(params![from.0, to.0, kind.as_str()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (writer, seq, content) = row?;
            let address = WriterId::parse(&writer)
                .ok()
                .zip(seq_of(seq))
                .map(|(writer, seq)| Address::new(writer, seq))
                .ok_or_else(|| StoreError::Corrupt {
                    address: None,
                    what: format!("the address of a {} event", kind.as_str()),
                })?;
            let parsed = content.map(|c| serde_json::from_str(&c)).transpose().ok();
            found.extend(parsed.map(|content| (address, content)));
        }

        Ok((found, to))
    }
}

#[cfg(test)]
mod tests;
