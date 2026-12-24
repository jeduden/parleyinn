//! Payloads no event names (SEC-31). An append writes each payload before
//! its transaction commits, under a name only that event's commitment
//! key gives (REC-09), so one that a crash or a failed commit cut short
//! leaves its content in a file no address reaches, and the command run
//! again writes another. Such a file is no part of the record and may be a copy
//! of what a purge erases, so every purge removes each there is.

use std::collections::BTreeSet;

use record::commitment::CommitmentKey;
use rusqlite::{Connection, Row};

use super::{PAYLOAD, journal, scan};
use crate::{Store, StoreError, payload};

/// The payloads no event named when a purge was planned.
pub(super) struct Unnamed {
    names: BTreeSet<String>,
    /// The row id of the newest event there was before they were listed.
    newest: i64,
}

impl Store {
    /// The payloads no event names, among them any that an append still
    /// under way writes.
    pub(super) fn unnamed_payloads(&self) -> Result<Unnamed, StoreError> {
        let newest = scan::newest(&self.conn)?;
        let mut names = self
            .payloads
            .names_with_temporary()
            .map_err(StoreError::Io)?;
        remove_named(&self.conn, &mut names, 0)?;

        Ok(Unnamed { names, newest })
    }
}

impl Unnamed {
    /// Journals the removal of each payload no event names yet, and
    /// returns how many there are. `tx` is the purge's transaction: it
    /// holds the write lock, so no append is under way, and one that was
    /// has committed or never will.
    pub(super) fn journal(mut self, tx: &Connection) -> Result<u64, StoreError> {
        remove_named(tx, &mut self.names, self.newest)?;
        for name in &self.names {
            journal(tx, PAYLOAD, name)?;
        }

        Ok(self.names.len() as u64)
    }
}

/// Takes out of `names` each payload an event whose row id is past
/// `after` names.
fn remove_named(
    conn: &Connection,
    names: &mut BTreeSet<String>,
    after: i64,
) -> Result<(), StoreError> {
    if names.is_empty() {
        return Ok(());
    }
    let mut statement = conn.prepare(
        "SELECT payload, commitment_key FROM events WHERE rowid > ?1 AND payload IS NOT NULL",
    )?;
    let mut rows = statement.query([after])?;
    while let Some(row) = rows.next()? {
        if let Some(name) = named_by(row) {
            names.remove(&name);
        }
    }

    Ok(())
}

/// The payload the event in `row` names; the one its commitment key
/// gives, when that name is damaged, so a purge neither fails over it nor
/// gives the payload up.
fn named_by(row: &Row<'_>) -> Option<String> {
    row.get(0).ok().or_else(|| {
        let key: String = row.get(1).ok()?;

        Some(payload::name(&CommitmentKey::from_hex(&key).ok()?))
    })
}

#[cfg(test)]
mod tests;
