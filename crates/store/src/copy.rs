//! A consistent copy of the store (ADM-06): `store.db`, the search index
//! and the payloads the copied events name, as they stood at one moment.
//! Writers wait while it is made. Each database is written afresh by
//! `VACUUM INTO`, so no freed page, and nothing a purge erased, goes
//! with it (SEC-31). It holds no key: the store keeps none (SEC-10).

use std::fs;
use std::io;
use std::path::Path;

use rusqlite::{Connection, params};

use crate::payload::{OsDisk, Payloads};
use crate::search_index;
use crate::{BUSY, Store, StoreError, create_owner_only};

/// The file the copied store is.
const STORE: &str = "store.db";

/// Every payload an event names.
const NAMED: &str =
    "SELECT DISTINCT payload FROM events WHERE payload IS NOT NULL ORDER BY payload";

impl Store {
    /// Copies the store into the directory `dir`, which holds none of
    /// these files yet: `store.db`, the search index and each payload
    /// an event names, readable only by their owner. A payload that is
    /// missing here is missing there, which `parinn verify` reports on
    /// the copy as on the store. `meanwhile` then runs while writers
    /// still wait, for what has to be copied as of the same moment.
    ///
    /// # Errors
    ///
    /// Fails while a purge is pending, when another process keeps the
    /// store locked past the wait, when a file cannot be written, or
    /// when `meanwhile` fails.
    pub fn copy_to<E: From<StoreError>>(
        &self,
        dir: &Path,
        meanwhile: impl FnOnce() -> Result<(), E>,
    ) -> Result<(), E> {
        let lock = self.copy_under_lock(dir)?;
        meanwhile()?;

        Ok(lock.execute_batch("ROLLBACK").map_err(StoreError::from)?)
    }

    /// Copies the store into `dir`, returning the connection that still
    /// holds the write lock.
    fn copy_under_lock(&self, dir: &Path) -> Result<Connection, StoreError> {
        // Writers wait for this second connection's write lock, so the
        // store, the index and the payloads are of one moment.
        let lock = Connection::open(self.conn.path().unwrap_or_default())?;
        lock.busy_timeout(BUSY)?;
        lock.execute_batch("BEGIN IMMEDIATE")?;
        if self.purge_pending()? {
            return Err(StoreError::PurgePending);
        }
        let store = dir.join(STORE);
        self.vacuum_into("main", &store)?;
        if search_index::attached(&self.conn)? {
            self.vacuum_into(search_index::SCHEMA_NAME, &dir.join(search_index::FILE))?;
        }
        self.copy_payloads(&store, &dir.join("payloads"))?;

        Ok(lock)
    }

    /// Writes the database `schema` afresh into `file`, readable only
    /// by its owner, and syncs it.
    fn vacuum_into(&self, schema: &str, file: &Path) -> Result<(), StoreError> {
        create_owner_only(file)?;
        let text = file
            .to_str()
            .ok_or_else(|| StoreError::Io(io::Error::other("the copy's path is not text")))?;
        self.conn
            .execute(&format!("VACUUM {schema} INTO ?1"), params![text])?;

        fs::File::open(file)
            .and_then(|f| f.sync_all())
            .map_err(StoreError::Io)
    }

    /// Writes into `dir` each payload the store copied to `store` names.
    fn copy_payloads(&self, store: &Path, dir: &Path) -> Result<(), StoreError> {
        let copy = Connection::open(store)?;
        let mut statement = copy.prepare(NAMED)?;
        let names = statement.query_map([], |r| r.get::<_, String>(0))?;
        let payloads = Payloads::new(dir.to_path_buf(), Box::new(OsDisk));
        for name in names {
            let name = name?;
            match self.payloads.read(&name) {
                Ok(bytes) => payloads.write(&name, &bytes).map_err(StoreError::Io)?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(StoreError::Io(e)),
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests;
