//! Payloads no event references (SEC-31). An append writes each payload
//! before its transaction commits, under a name only that event's
//! commitment key gives (REC-09), so one that a crash or a failed commit
//! cut short leaves its content in a file no address reaches, and the
//! command run again writes another. Such a file is no part of the record and may be a copy
//! of what a purge erases, so every purge removes each there is.

use std::collections::BTreeSet;

use record::commitment::CommitmentKey;
use rusqlite::{Connection, Row};

use super::{PAYLOAD, Unread, journal, pending_payloads, scan};
use crate::{Store, StoreError, payload};

/// What [`referenced_by`] reads of each event past a row id that
/// references a payload.
const REFERENCES: &str = "SELECT payload, commitment_key, rowid FROM events
    WHERE rowid > ?1 AND payload IS NOT NULL";
const STAYS: &str = "SELECT 1 FROM events WHERE rowid = ?1 AND payload IS NOT NULL";

/// The payloads no event referenced when a purge was planned.
pub(super) struct Unreferenced {
    names: BTreeSet<String>,
    /// The row id of the newest event there was before they were listed.
    newest: i64,
    /// The events, by row id, whose payload cannot be told: one of
    /// `names` may be theirs.
    untold: Unread,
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
        let untold = remove_referenced(&self.conn, &mut names, 0)?;

        Ok(Unreferenced {
            names,
            newest,
            untold,
        })
    }
}

impl Unreferenced {
    /// Journals the removal of each payload no event references yet, and
    /// returns how many there are. `tx` is the purge's transaction: it
    /// holds the write lock, so no append is under way, and one that was
    /// has committed or never will. No later event takes a name so
    /// journalled: an append draws a new commitment key, and a backup
    /// restore refuses a payload a pending purge still removes.
    ///
    /// One a pending purge still removes is journalled already, under its
    /// event's address: it is neither journalled nor counted again.
    ///
    /// While an event that stays has a payload that cannot be told, any
    /// of them may be its, so none is removed (I1), and the event joins
    /// `unread` (I6).
    pub(super) fn journal(
        mut self,
        tx: &Connection,
        unread: &mut Unread,
    ) -> Result<u64, StoreError> {
        let later = remove_referenced(tx, &mut self.names, self.newest)?;
        self.untold.extend(later);
        for pending in pending_payloads(tx)? {
            self.names.remove(&pending);
        }
        if self.names.is_empty() {
            return Ok(0);
        }
        let mut stays = tx.prepare(STAYS)?;
        let mut kept = false;
        for row in self.untold {
            if stays.exists([row])? {
                unread.insert(row);
                kept = true;
            }
        }
        if kept {
            return Ok(0);
        }
        for name in &self.names {
            journal(tx, PAYLOAD, name)?;
        }

        Ok(self.names.len() as u64)
    }
}

/// Takes out of `names` each payload an event whose row id is past
/// `after` references, and returns the events whose payload cannot be
/// told: their name or key is damaged, and no payload there is has the
/// name either gives.
fn remove_referenced(
    conn: &Connection,
    names: &mut BTreeSet<String>,
    after: i64,
) -> Result<Unread, StoreError> {
    let mut untold = Unread::new();
    if names.is_empty() {
        return Ok(untold);
    }
    let listed = names.clone();
    let mut statement = conn.prepare(REFERENCES)?;
    let mut rows = statement.query([after])?;
    while let Some(row) = rows.next()? {
        let given = referenced_by(row);
        let told = matches!(&given[..], [named, by_key] if named == by_key);
        if !told && !given.iter().any(|name| listed.contains(name)) {
            untold.insert(row.get(2)?);
        }
        for name in given {
            names.remove(&name);
        }
    }

    Ok(untold)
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
