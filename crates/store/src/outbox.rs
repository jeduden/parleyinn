//! The audit outbox (OPS-07): the audit entries principal acts still owe
//! the audit log. The record is this store and the log a file beside it,
//! and no transaction spans both, so an act's entry is owed in the
//! transaction that records the act, and struck off once the log holds
//! it: a crash between the two loses no entry, only delays it. What is
//! owed is fixed text, addresses and selectors, as in the entry itself.

use record::id::{Address, WriterId};
use rusqlite::{Connection, TransactionBehavior, params};

use crate::{NewEvent, Out, Store, StoreError};

/// The outbox, made with the first act that owes an entry.
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS audit_outbox (
    id INTEGER PRIMARY KEY,
    act TEXT NOT NULL,
    operation TEXT NOT NULL,
    detail TEXT NOT NULL,
    range TEXT,
    count INTEGER,
    selected TEXT,
    copy INTEGER NOT NULL
) STRICT;
";

const HAS_OUTBOX: &str = "SELECT count(*) FROM sqlite_master WHERE name = 'audit_outbox'";
const OWE: &str = "INSERT INTO audit_outbox (act, operation, detail, range, count, selected, copy)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)";
const OWED: &str = "SELECT id, act, operation, detail, range, count, selected, copy
    FROM audit_outbox ORDER BY id";

/// What the audit entry of an act says beside the act's address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owing {
    /// The operation that took the act.
    pub operation: String,
    /// What the act did, or what `count` counts, in fixed text.
    pub detail: String,
    /// The range the entry names, for one of a purge.
    pub range: Option<String>,
    /// How many of what `detail` names a purge erased that lies in no
    /// range, such as prompt commitments (SEC-31).
    pub count: Option<u64>,
    /// The selector that chose what it names, or what that is a copy of,
    /// when no one named it.
    pub selected: Option<String>,
    /// Whether the range holds a copy of an event the purge erased (SEC-31).
    pub copy: bool,
}

/// An audit entry the act at `act` owes the audit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owed {
    id: i64,
    pub act: Address,
    pub entry: Owing,
}

impl Store {
    /// Appends `act` to `writer`'s log and owes the audit log each entry
    /// of `owed` for it, in one transaction. Returns the act's address.
    ///
    /// # Errors
    ///
    /// As [`append`](Self::append); nothing is recorded or owed then.
    pub fn append_owing(
        &mut self,
        writer: WriterId,
        act: &NewEvent,
        owed: &[Owing],
    ) -> Result<Option<Address>, StoreError> {
        let to = Out {
            payloads: &self.payloads,
            threshold: self.threshold,
        };
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let address = to
            .append_chunk(&tx, writer, std::slice::from_ref(act), true)?
            .first()
            .copied();
        address.map(|act| owe(&tx, act, owed)).transpose()?;
        tx.commit()?;

        Ok(address)
    }

    /// The audit entries still owed, oldest first.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a row names no address.
    pub fn owed(&self) -> Result<Vec<Owed>, StoreError> {
        if !has_outbox(&self.conn)? {
            return Ok(Vec::new());
        }
        let mut statement = self.conn.prepare(OWED)?;
        let rows = statement.query_map([], |r| {
            let count = r.get::<_, Option<i64>>(5)?.map(counted).transpose()?;
            let entry = Owing {
                operation: r.get(2)?,
                detail: r.get(3)?,
                range: r.get(4)?,
                count,
                selected: r.get(6)?,
                copy: r.get(7)?,
            };
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, entry))
        })?;

        rows.map(|row| {
            let (id, act, entry) = row?;
            let (act, _) = Address::parse(&act).map_err(|e| StoreError::Corrupt {
                address: None,
                what: format!("act of an owed audit entry: {e}"),
            })?;
            Ok(Owed { id, act, entry })
        })
        .collect()
    }

    /// Strikes `owed` off, once the audit log holds its entry. Striking
    /// one off again changes nothing.
    ///
    /// # Errors
    ///
    /// Fails, leaving it owed, when SQLite does.
    pub fn strike_off(&mut self, owed: &Owed) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM audit_outbox WHERE id = ?1", [owed.id])?;

        Ok(())
    }
}

/// Owes the audit log each entry of `owed` for the act at `act`, in the
/// caller's transaction.
pub(crate) fn owe(conn: &Connection, act: Address, owed: &[Owing]) -> Result<(), StoreError> {
    if owed.is_empty() {
        return Ok(());
    }
    conn.execute_batch(SCHEMA)?;
    for entry in owed {
        // One no row holds fails the act, which records and erases
        // nothing, never shrinks (I6).
        let count = entry.count.map(i64::try_from).transpose();
        let count = count.map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        conn.execute(
            OWE,
            params![
                act.to_string(),
                entry.operation,
                entry.detail,
                entry.range,
                count,
                entry.selected,
                entry.copy
            ],
        )?;
    }

    Ok(())
}

/// Whether the store made the outbox.
fn has_outbox(conn: &Connection) -> Result<bool, StoreError> {
    Ok(conn.query_row(HAS_OUTBOX, [], |r| r.get::<_, bool>(0))?)
}

/// The count an owed entry holds as `n`: one below zero is damage, never
/// a count of none (I6).
fn counted(n: i64) -> rusqlite::Result<u64> {
    u64::try_from(n).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(5, n))
}

#[cfg(test)]
mod tests;
