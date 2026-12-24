//! Payloads no event references (SEC-31). An append writes each payload
//! before its transaction commits, under a name only that event's
//! commitment key gives (REC-09), so one that a crash or a failed commit
//! cut short leaves its content in a file no address reaches, and the
//! command run again writes another. Such a file is no part of the record and may be a copy
//! of what a purge erases, so every purge removes each there is.

use std::collections::BTreeSet;

use record::commitment::CommitmentKey;
use rusqlite::{Connection, Row};

use super::{PAYLOAD, journal, scan};
use crate::{Store, StoreError, payload};

/// What [`referenced_by`] reads of each event past a row id that
/// references a payload.
const REFERENCES: &str = "SELECT payload, commitment_key FROM events
    WHERE rowid > ?1 AND payload IS NOT NULL";

/// The payloads no event referenced when a purge was planned.
pub(super) struct Unreferenced {
    names: BTreeSet<String>,
    /// The row id of the newest event there was before they were listed.
    newest: i64,
}

impl Store {
    /// The payloads no event references, among them any that an append
    /// still under way writes.
    pub(super) fn unreferenced_payloads(&self) -> Result<Unreferenced, StoreError> {
        let newest = scan::newest(&self.conn)?;
        let mut names = self
            .payloads
            .names_with_temporary()
            .map_err(StoreError::Io)?;
        remove_referenced(&self.conn, &mut names, 0)?;

        Ok(Unreferenced { names, newest })
    }
}

impl Unreferenced {
    /// Journals the removal of each payload no event references yet, and
    /// returns how many there are. `tx` is the purge's transaction: it
    /// holds the write lock, so no append is under way, and one that was
    /// has committed or never will.
    pub(super) fn journal(mut self, tx: &Connection) -> Result<u64, StoreError> {
        remove_referenced(tx, &mut self.names, self.newest)?;
        for name in &self.names {
            journal(tx, PAYLOAD, name)?;
        }

        Ok(self.names.len() as u64)
    }
}

/// Takes out of `names` each payload an event whose row id is past
/// `after` references.
fn remove_referenced(
    conn: &Connection,
    names: &mut BTreeSet<String>,
    after: i64,
) -> Result<(), StoreError> {
    if names.is_empty() {
        return Ok(());
    }
    let mut statement = conn.prepare(REFERENCES)?;
    let mut rows = statement.query([after])?;
    while let Some(row) = rows.next()? {
        for name in referenced_by(row) {
            names.remove(&name);
        }
    }

    Ok(())
}

/// The payload an event references, `row` reading its `payload` and
/// `commitment_key`: the one the row names and the one its key gives,
/// which differ only where one of them is damaged. A purge then neither
/// fails over it, nor takes the payload of an event that stays, nor
/// leaves that of one it erases. None for content kept in the row.
pub(super) fn referenced_by(row: &Row<'_>) -> Vec<String> {
    let named = match row.get::<_, Option<String>>(0) {
        Ok(None) => return Vec::new(),
        named => named.ok().flatten().filter(|name| payload::is_name(name)),
    };
    let key = row.get::<_, String>(1).ok();
    let given = key.and_then(|key| Some(payload::name(&CommitmentKey::from_hex(&key).ok()?)));

    named.into_iter().chain(given).collect()
}

#[cfg(test)]
mod tests;
