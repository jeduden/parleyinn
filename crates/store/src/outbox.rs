//! The audit outbox (OPS-07): the audit entries principal acts, and
//! purges under a retention policy (ADM-07), still owe the audit log. The
//! record is this store and the log a file beside it, and no transaction
//! spans both, so an entry is owed in the transaction that records the
//! act or erases for the purge, and struck off once the log holds it: a
//! crash between the two loses no entry, only delays it. What is owed is
//! fixed text, addresses, selectors and settings keys, as in the entry
//! itself.

use record::id::{Address, WriterId};
use rusqlite::{Connection, TransactionBehavior, params};

use crate::{NewEvent, Out, Store, StoreError};

/// The outbox, made with the first act or purge that owes an entry. An id
/// is never given twice: a command that strikes off an entry another one
/// struck off already would else take a later entry with it.
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS audit_outbox (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    act TEXT,
    purge INTEGER,
    operation TEXT NOT NULL,
    detail TEXT NOT NULL,
    range TEXT,
    count INTEGER,
    selected TEXT,
    copy INTEGER NOT NULL,
    policies TEXT NOT NULL DEFAULT '',
    CHECK ((act IS NULL) != (purge IS NULL))
) STRICT;
";

const HAS_OUTBOX: &str = "SELECT count(*) FROM sqlite_master WHERE name = 'audit_outbox'";
const OWE: &str = "INSERT INTO audit_outbox
    (act, purge, operation, detail, range, count, selected, copy, policies)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)";
const OWED: &str =
    "SELECT id, act, purge, operation, detail, range, count, selected, copy, policies
    FROM audit_outbox ORDER BY id";
const STRIKE_OFF: &str = "DELETE FROM audit_outbox WHERE id = ?1";

/// What parts the settings keys of an owed entry's policies: no key holds
/// one.
const BETWEEN: &str = "\n";

/// What an owed audit entry says beside what owes it.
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
    /// The settings keys of the retention policies behind a purge; none
    /// for an act.
    pub policies: Vec<String>,
}

/// What owes the audit log an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwedBy {
    /// The principal act at this address.
    Act(Address),
    /// The purge under a retention policy that was this one of the store's
    /// purges, from 1: it records no act, and no other event when it
    /// erased prompt commitments alone.
    Purge(u64),
}

/// An audit entry still owed the audit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owed {
    id: i64,
    pub by: OwedBy,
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
        address
            .map(|act| owe(&tx, OwedBy::Act(act), owed))
            .transpose()?;
        tx.commit()?;

        Ok(address)
    }

    /// The audit entries still owed, oldest first.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a row names neither an act nor a purge.
    pub fn owed(&self) -> Result<Vec<Owed>, StoreError> {
        if !has_outbox(&self.conn)? {
            return Ok(Vec::new());
        }
        let mut statement = self.conn.prepare(OWED)?;
        let rows = statement.query_map([], |r| {
            let count = r.get::<_, Option<i64>>(6)?;
            let policies: String = r.get(9)?;
            let entry = Owing {
                operation: r.get(3)?,
                detail: r.get(4)?,
                range: r.get(5)?,
                count: count.map(|n| counted(6, n)).transpose()?,
                selected: r.get(7)?,
                copy: r.get(8)?,
                policies: policies
                    .split_terminator(BETWEEN)
                    .map(str::to_owned)
                    .collect(),
            };
            let purge = r.get::<_, Option<i64>>(2)?;
            let purge = purge.map(|n| counted(2, n)).transpose()?;
            Ok((r.get(0)?, r.get(1)?, purge, entry))
        })?;

        rows.map(|row| {
            let (id, act, purge, entry) = row?;
            Ok(Owed {
                id,
                by: owes(act, purge)?,
                entry,
            })
        })
        .collect()
    }

    /// Strikes `owed` off, in one transaction, once the audit log holds
    /// each one's entry. Striking one off again changes nothing.
    ///
    /// # Errors
    ///
    /// Fails, leaving them all owed, when SQLite does.
    pub fn strike_off(&mut self, owed: &[Owed]) -> Result<(), StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for owed in owed {
            tx.execute(STRIKE_OFF, [owed.id])?;
        }

        Ok(tx.commit()?)
    }
}

/// What owes the entry of a row whose columns read `act` and `purge`.
fn owes(act: Option<String>, purge: Option<u64>) -> Result<OwedBy, StoreError> {
    let corrupt = |why: String| StoreError::Corrupt {
        address: None,
        what: format!("act of an owed audit entry: {why}"),
    };
    if let Some(number) = purge {
        return Ok(OwedBy::Purge(number));
    }
    let act = act.ok_or_else(|| corrupt("none, and no purge".to_owned()))?;
    let (act, _) = Address::parse(&act).map_err(|e| corrupt(e.to_string()))?;

    Ok(OwedBy::Act(act))
}

/// OwedBy the audit log each entry of `owed` for `by`, in the caller's
/// transaction.
pub(crate) fn owe(conn: &Connection, by: OwedBy, owed: &[Owing]) -> Result<(), StoreError> {
    if owed.is_empty() {
        return Ok(());
    }
    conn.execute_batch(SCHEMA)?;
    let (act, purge) = match by {
        OwedBy::Act(act) => (Some(act.to_string()), None),
        OwedBy::Purge(number) => (None, Some(column(number)?)),
    };
    for entry in owed {
        // One no row holds fails the act, which records and erases
        // nothing, never shrinks (I6).
        let count = entry.count.map(column).transpose()?;
        conn.execute(
            OWE,
            params![
                act,
                purge,
                entry.operation,
                entry.detail,
                entry.range,
                count,
                entry.selected,
                entry.copy,
                entry.policies.join(BETWEEN)
            ],
        )?;
    }

    Ok(())
}

/// `n` as a column holds it.
fn column(n: u64) -> rusqlite::Result<i64> {
    i64::try_from(n).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

/// Whether the store made the outbox.
fn has_outbox(conn: &Connection) -> Result<bool, StoreError> {
    Ok(conn.query_row(HAS_OUTBOX, [], |r| r.get::<_, bool>(0))?)
}

/// The count the column `at` of an owed entry holds as `n`: one below
/// zero is damage, never a count of none (I6).
fn counted(at: usize, n: i64) -> rusqlite::Result<u64> {
    u64::try_from(n).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(at, n))
}

#[cfg(test)]
mod tests;
