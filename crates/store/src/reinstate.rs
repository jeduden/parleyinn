//! Reinstating events from a copy of a store (ADM-06): the store's part
//! of a backup restore. The caller verifies the copy and decides which
//! seats and which ranges of events this store lacks. The store writes
//! them, the events the caller records of it and nothing else in one
//! transaction, which commits only when the caller's check passes.
//!
//! An event keeps its address, header, hash, cited heads, commitment key
//! and transcript timestamp (REC-10), and one a purge erased stays
//! erased. Where its content lives follows this store's own payload
//! threshold (REC-09), and the search index is derived here (I10). No
//! transcript source, ingested run, hook observation, kept origin or
//! index row is taken from the copy.

use record::canonical;
use record::chain::Link;
use record::digest::RecordDigest;
use rusqlite::{Transaction, TransactionBehavior};

use crate::insert::Inserts;
use crate::search_index::{CHUNK, Indexing};
use crate::segment::{self, Segment};
use crate::{
    Address, NewEvent, Out, Seq, Store, StoreError, Stored, StoredSeat, WriterId, insert_seat,
    newest, sql,
};

/// One range of a writer's log a backup restore reinstates from a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reinstate {
    pub writer: WriterId,
    pub first: Seq,
    pub last: Seq,
}

/// What a backup restore takes from a copy (ADM-06).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reinstated {
    /// The seats this store lacks, with events or without.
    pub seats: Vec<StoredSeat>,
    /// The ranges of events it lacks.
    pub ranges: Vec<Reinstate>,
}

impl Store {
    /// Reinstates what `taken` names of `copy` and appends `record` to
    /// `device`'s log, in one transaction that commits only when `check`
    /// passes on this store with all of it in (ADM-06). Returns the
    /// addresses of `record`.
    ///
    /// `check` reads this store inside the transaction, through
    /// [`snapshot`](Self::snapshot) too. A read that begins a
    /// transaction of its own fails there, as
    /// [`search_index_is_derived`](Self::search_index_is_derived) does.
    ///
    /// # Errors
    ///
    /// Fails, with nothing in the record changed, when `check` or SQLite
    /// does, when the copy lacks an event of a range, when a range does
    /// not follow the newest event this store holds of its writer, when
    /// an event has no canonical encoding, or when a payload cannot be
    /// read or written.
    pub fn reinstate<E: From<StoreError>>(
        &mut self,
        copy: &Self,
        taken: &Reinstated,
        device: WriterId,
        record: &[NewEvent],
        check: impl FnOnce(&Self) -> Result<(), E>,
    ) -> Result<Vec<Address>, E> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(StoreError::from)?;
        let mut writes = Reinstating::begin(self, &tx, copy)?;
        writes.all(taken)?;
        let appended = writes.out.append_chunk(&tx, device, record, true)?;
        drop(writes);
        check(self)?;
        tx.commit().map_err(StoreError::from)?;

        Ok(appended)
    }
}

/// What one backup restore writes, inside its transaction `tx`.
struct Reinstating<'t> {
    tx: &'t Transaction<'t>,
    copy: &'t Store,
    out: Out<'t>,
    inserts: Inserts<'t>,
}

impl<'t> Reinstating<'t> {
    /// Ready to write what `copy` holds into `store`.
    fn begin(
        store: &'t Store,
        tx: &'t Transaction<'t>,
        copy: &'t Store,
    ) -> Result<Self, StoreError> {
        Ok(Self {
            tx,
            copy,
            out: Out {
                payloads: &store.payloads,
                threshold: store.threshold,
            },
            inserts: Inserts::prepare(tx)?,
        })
    }

    /// Reinstates the seats and ranges of `taken`.
    fn all(&mut self, taken: &Reinstated) -> Result<(), StoreError> {
        for seat in &taken.seats {
            insert_seat(self.tx, seat)?;
        }
        for range in &taken.ranges {
            self.range(range)?;
        }

        Ok(())
    }

    /// Reinstates the events of `range`, read from the copy a chunk at a
    /// time and each chained to the one before it, and their segments.
    fn range(&mut self, range: &Reinstate) -> Result<(), StoreError> {
        let writer = range.writer;
        let mut next = newest(self.tx, writer)?;
        let (mut after, last) = (sql(range.first) - 1, sql(range.last));
        while after < last {
            let limit = CHUNK.min(last - after);
            let chunk = self
                .copy
                .supported_rows(writer, "AND seq > ?2", after, limit)?;
            let Some(end) = chunk.last().map(|s| s.link.header.address.seq) else {
                return Err(StoreError::NotInCopy {
                    address: Address::new(writer, range.last),
                });
            };
            let mut indexing = Indexing::open(self.tx, writer)?;
            for stored in chunk {
                next = after_link(&stored.link, next)?;
                self.event(stored, &mut indexing)?;
            }
            indexing.done_to(end.get())?;
            after = sql(end);
        }

        self.segments(range)
    }

    /// Inserts one event as the copy holds it and indexes its text. One
    /// a purge erased keeps its header, hash and cited heads alone.
    fn event(&mut self, stored: Stored, indexing: &mut Indexing<'_>) -> Result<(), StoreError> {
        let Link { header, hash } = stored.link;
        let (Some(content), Some(commitment_key)) = (stored.content, stored.commitment_key) else {
            return self.inserts.event(&header, hash, None);
        };
        let new = NewEvent {
            kind: header.kind,
            provenance: header.provenance.clone(),
            content,
            commitment_key,
            transcript_timestamp: stored.transcript_timestamp,
        };
        let canonical = canonical::encode(&new.content).map_err(StoreError::Encoding)?;
        let body = self.out.kept(header.address, &new, canonical)?;
        self.inserts.event(&header, hash, Some((&new, &body)))?;

        indexing.add(header.address.seq, &new.content)
    }

    /// Stores the copy's segments of `range`, each cut to it and closed
    /// (REC-19).
    fn segments(&self, range: &Reinstate) -> Result<(), StoreError> {
        for held in self.copy.segments(range.writer)? {
            let (first, last) = (held.first.max(range.first), held.last.min(range.last));
            if first <= last {
                let cut = Segment {
                    first,
                    last,
                    closed: true,
                    ..held
                };
                segment::insert(self.tx, &cut)?;
            }
        }

        Ok(())
    }
}

/// The seq and the hash the event after `link` chains to, `link` itself
/// being the event `next` names so. The table's key refuses a second
/// event at one seq, and nothing in it a gap or another history.
fn after_link(link: &Link, next: (u64, RecordDigest)) -> Result<(u64, RecordDigest), StoreError> {
    let address = link.header.address;
    if (address.seq.get(), link.header.prev_hash) != next {
        return Err(StoreError::NotNext { address });
    }

    Ok((address.seq.get() + 1, link.hash))
}

#[cfg(test)]
mod tests;
