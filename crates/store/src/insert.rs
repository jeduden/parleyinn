//! How the store writes an event's row (§8.2): its header and hash, its
//! content inline or its payload's reference (REC-09), its commitment
//! key and transcript timestamp, and the heads it cites.

use record::digest::RecordDigest;
use record::header::EventHeader;
use rusqlite::{Connection, Statement, params};

use crate::{NewEvent, PayloadReference, StoreError, sql};

/// Where a new event's content goes.
pub(crate) enum Body {
    /// Inline in its row: its canonical encoding.
    Inline(String),
    /// In the payload store, its row keeping the reference.
    Payload(PayloadReference),
}

/// Inserts an event's row.
const EVENT: &str =
    "INSERT INTO events (writer, seq, kind, provenance, prev_hash, commitment, hash, content,
                         commitment_key, preview, payload, payload_size, transcript_timestamp)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)";

/// Inserts one head an event cites.
const HEAD: &str = "INSERT INTO event_heads (writer, seq, other_writer, other_seq, other_hash)
     VALUES (?1, ?2, ?3, ?4, ?5)";

/// The statements an append transaction inserts its events with,
/// prepared once for all of them.
pub(crate) struct Inserts<'t> {
    event: Statement<'t>,
    head: Statement<'t>,
}

impl<'t> Inserts<'t> {
    /// The statements, prepared on `conn`.
    pub(crate) fn prepare(conn: &'t Connection) -> Result<Self, StoreError> {
        Ok(Self {
            event: conn.prepare(EVENT)?,
            head: conn.prepare(HEAD)?,
        })
    }

    /// Inserts the row of the new event `new`, whose header is `header`
    /// and hash `hash`, its content kept as `body`, and the heads it
    /// cites.
    pub(crate) fn event(
        &mut self,
        header: &EventHeader,
        hash: RecordDigest,
        new: &NewEvent,
        body: &Body,
    ) -> Result<(), StoreError> {
        let id = header.address.writer.to_string();
        let seq = sql(header.address.seq);
        let (content, reference) = match body {
            Body::Inline(text) => (Some(text.as_str()), None),
            Body::Payload(r) => (None, Some(r)),
        };
        self.event.execute(params![
            id,
            seq,
            header.kind.as_str(),
            header.provenance.name(),
            header.prev_hash.to_string(),
            header.commitment.to_string(),
            hash.to_string(),
            content,
            new.commitment_key.to_hex(),
            reference.map(|r| r.preview.as_str()),
            reference.map(|r| r.name.as_str()),
            reference.map(|r| sql_size(r.size)),
            new.transcript_timestamp,
        ])?;
        for seen in &header.heads {
            let inserted = self.head.execute(params![
                id,
                seq,
                seen.address.writer.to_string(),
                sql(seen.address.seq),
                seen.head.to_string()
            ]);
            inserted?;
        }

        Ok(())
    }
}

/// A payload's size as SQLite stores it: no file is so long that it does
/// not fit.
fn sql_size(size: u64) -> i64 {
    i64::try_from(size).unwrap_or(i64::MAX)
}
