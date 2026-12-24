//! A consistent copy of the store (ADM-06): `store.db`, the search index
//! and the payloads the copied events name, as they stood at one moment.
//! Other processes wait to write while both databases are copied, not
//! while they are synced to disk nor while most payloads are copied:
//! those held when the copy starts are copied before, and under the write
//! lock those written since are added and those purged since removed.
//! Each database is written afresh by `VACUUM INTO`, so nothing a purge
//! erased goes with it (SEC-31). The copy holds each event's commitment
//! key with its content, and none of the seat, device, token, recovery or
//! at-rest keys, which the store never holds (SEC-10). Prompt commitments
//! are erased from it with their keys, which stay on this node (PRV-08).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, params};

use crate::payload::{OsDisk, Payloads};
use crate::permissions::create_owner_only;
use crate::{BUSY, Store, StoreError};
use crate::{hook, search_index};

/// The file the copied store is.
const STORE: &str = "store.db";

/// Every payload an event names.
const NAMED: &str = "SELECT payload FROM events WHERE payload IS NOT NULL";

impl Store {
    /// Copies the store into the directory `dir`, which holds none of
    /// these files yet: `store.db`, the search index and each payload
    /// an event names, readable only by their owner. A payload that is
    /// missing here is missing there, which `parinn verify` reports on
    /// the copy as on the store. Gives back what `meanwhile` takes while
    /// other processes still wait to write: what has to be of the same
    /// moment as the copy.
    ///
    /// # Errors
    ///
    /// Fails while a purge is pending, when another process keeps the
    /// store locked past the wait, when a file cannot be written, or
    /// when `meanwhile` fails.
    pub fn copy_to<T, E: From<StoreError>>(
        &self,
        dir: &Path,
        meanwhile: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        let payloads = Payloads::new(dir.join("payloads"), Box::new(OsDisk));
        self.refuse_pending_purge()?;
        self.copy_payloads(&names(&self.payloads)?, &payloads)?;
        let lock = self.write_lock()?;
        self.refuse_pending_purge()?;
        let databases = self.copy_databases(dir)?;
        self.settle_payloads(&dir.join(STORE), &payloads)?;
        let taken = meanwhile()?;
        lock.execute_batch("ROLLBACK").map_err(StoreError::from)?;
        for database in &databases {
            sync_file(database)?;
        }

        Ok(taken)
    }

    /// Fails while a purge is pending: a file may still hold what it
    /// erased.
    fn refuse_pending_purge(&self) -> Result<(), StoreError> {
        if self.purge_pending()? {
            return Err(StoreError::PurgePending);
        }

        Ok(())
    }

    /// A second connection holding the store's write lock, for which
    /// other processes wait to write until it rolls back or closes.
    fn write_lock(&self) -> Result<Connection, StoreError> {
        // Given no path, SQLite would lock an unnamed temporary database.
        let path = self.conn.path().filter(|p| !p.is_empty());
        let lock = Connection::open(path.ok_or_else(|| not_text("the store"))?)?;
        lock.busy_timeout(BUSY)?;
        lock.execute_batch("BEGIN IMMEDIATE")?;

        Ok(lock)
    }

    /// Copies the store's database into `dir`, but for its prompt
    /// commitments, and the search index's when it is attached; gives
    /// back the files, still to be synced to disk.
    fn copy_databases(&self, dir: &Path) -> Result<Vec<PathBuf>, StoreError> {
        let store = dir.join(STORE);
        self.vacuum_into("main", &store)?;
        hook::erase_prompt_commitments(&Connection::open(&store)?)?;
        let mut written = vec![store];
        if search_index::attached(&self.conn)? {
            let index = dir.join(search_index::FILE);
            self.vacuum_into(search_index::SCHEMA_NAME, &index)?;
            written.push(index);
        }

        Ok(written)
    }

    /// Writes the database `schema` afresh into `file`, readable only
    /// by its owner.
    fn vacuum_into(&self, schema: &str, file: &Path) -> Result<(), StoreError> {
        create_owner_only(file)?;
        let text = file.to_str().ok_or_else(|| not_text("the copy"))?;
        self.conn
            .execute(&format!("VACUUM {schema} INTO ?1"), params![text])?;

        Ok(())
    }

    /// Makes `payloads` hold what the events of the copied `store` name:
    /// copies each one written since `payloads` was filled, and removes
    /// each one purged since.
    fn settle_payloads(&self, store: &Path, payloads: &Payloads) -> Result<(), StoreError> {
        let copy = Connection::open_with_flags(store, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let named = named(&copy)?;
        let copied = names(payloads)?;
        self.copy_payloads(named.difference(&copied), payloads)?;
        for purged in copied.difference(&named) {
            payloads.remove(purged).map_err(StoreError::Io)?;
        }

        Ok(())
    }

    /// Copies each payload of `names` that the store holds into
    /// `payloads`.
    fn copy_payloads<'a>(
        &self,
        names: impl IntoIterator<Item = &'a String>,
        payloads: &Payloads,
    ) -> Result<(), StoreError> {
        for name in names {
            match self.payloads.read(name) {
                Ok(bytes) => payloads.write(name, &bytes).map_err(StoreError::Io)?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(StoreError::Io(e)),
            }
        }

        Ok(())
    }
}

/// The names of the payloads the events in `conn` name.
pub(crate) fn named(conn: &Connection) -> Result<BTreeSet<String>, StoreError> {
    let mut statement = conn.prepare(NAMED)?;
    let names = statement.query_map([], |r| r.get(0))?;

    Ok(names.collect::<Result<_, _>>()?)
}

/// Why SQLite cannot be handed the path of `what`.
fn not_text(what: &str) -> StoreError {
    StoreError::Io(io::Error::other(format!("{what}'s path is not text")))
}

/// Syncs `file` to disk: it is opened for writing, as Windows syncs no
/// other.
fn sync_file(file: &Path) -> Result<(), StoreError> {
    fs::OpenOptions::new()
        .write(true)
        .open(file)
        .and_then(|f| f.sync_all())
        .map_err(StoreError::Io)
}

/// The names of the payloads `payloads` holds.
fn names(payloads: &Payloads) -> Result<BTreeSet<String>, StoreError> {
    let names = payloads.names().map_err(StoreError::Io)?;

    Ok(names.into_iter().collect())
}

#[cfg(test)]
mod tests;
