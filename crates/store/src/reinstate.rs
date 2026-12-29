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
//! transcript source, ingested run, hook observation, kept origin, index
//! row or audit entry still owed (OPS-07) is taken from the copy.

use std::collections::BTreeSet;

use record::canonical;
use record::chain::Link;
use record::digest::RecordDigest;
use rusqlite::{Transaction, TransactionBehavior};

use crate::insert::Inserts;
use crate::outbox::{self, OwedBy, Owing};
use crate::search_index::{CHUNK, Indexing, slot_holder};
use crate::segment::{self, Segment};
use crate::{
    Address, CommitmentKey, NewEvent, Out, Seq, Store, StoreError, Stored, StoredSeat, WriterId,
    copy, insert_seat, newest, payload, purge, refuse_unsupported, sql,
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

/// Why a backup restore reinstated nothing, and what of it stayed in the
/// home all the same.
#[derive(Debug)]
pub struct NotReinstated<E> {
    pub why: E,
    pub left: Option<PayloadsLeft>,
}

/// Payloads a backup restore wrote that no event may name, as it was
/// rolled back, and that could not be removed: each holds content of the
/// copy until a backup restore of the same event writes it again.
#[derive(Debug)]
pub struct PayloadsLeft {
    /// Their names in the payload store, in order.
    pub payloads: Vec<String>,
    /// The first failure that kept one.
    pub why: StoreError,
}

impl Store {
    /// Reinstates what `taken` names of `copy` and appends `record` to
    /// `device`'s log, its first event, the principal act, owing the audit
    /// log each entry of `owed` (OPS-07), in one transaction that commits
    /// only when `check` passes on this store with all of it in (ADM-06).
    /// Returns the addresses of `record`.
    ///
    /// `check` reads this store inside the transaction, through
    /// [`snapshot`](Self::snapshot) too. A read that begins a
    /// transaction of its own fails there, as
    /// [`search_index_is_derived`](Self::search_index_is_derived) does.
    ///
    /// # Errors
    ///
    /// Fails, changing nothing and removing the payloads it wrote, or
    /// naming those it cannot remove, when `check` or SQLite does, when the
    /// copy lacks an event of a range, when a range does not follow the
    /// newest event this store holds of its writer or that one lies in a
    /// segment of an unsupported format version, when another writer holds
    /// the search index slot of a range's writer, when an event has no
    /// canonical encoding, or when a payload cannot be read or written or
    /// has the name of one held here. A commit that fails may still have reached `store.db`, as
    /// that of any append: the search index's file commits after it, and
    /// the next opener derives the index again.
    pub fn reinstate<E: From<StoreError>>(
        &mut self,
        copy: &Self,
        taken: &Reinstated,
        device: WriterId,
        record: &[NewEvent],
        owed: &[Owing],
        check: impl FnOnce(&Self) -> Result<(), E>,
    ) -> Result<Vec<Address>, NotReinstated<E>> {
        let mut written = BTreeSet::new();
        let write = |mut writes: Reinstating<'_>| {
            writes.all(taken)?;
            writes.record(device, record, owed)
        };
        let done = self.reinstated(copy, write, check, &mut written);

        done.map_err(|why| NotReinstated {
            why,
            left: self.remove_unnamed(&written),
        })
    }

    /// Does what `write` does and commits it when `check` passes, as
    /// [`reinstate`](Self::reinstate) says, but for clearing up after a
    /// failure: `written` gets the name of each payload it may have
    /// written by then. Returns the addresses `write` gives back.
    fn reinstated<E: From<StoreError>>(
        &self,
        copy: &Self,
        write: impl FnOnce(Reinstating<'_>) -> Result<Vec<Address>, StoreError>,
        check: impl FnOnce(&Self) -> Result<(), E>,
        written: &mut BTreeSet<String>,
    ) -> Result<Vec<Address>, E> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(StoreError::from)?;
        let appended = write(Reinstating::begin(self, &tx, copy, written)?)?;
        check(self)?;
        tx.commit().map_err(StoreError::from)?;

        Ok(appended)
    }

    /// Removes each payload of `written` that no event names, with what
    /// of it a write cut short left, and gives back those that stay. The
    /// events are read again, under the write lock: a commit that failed on
    /// the search index's file may have reached `store.db`, and another
    /// process may have reinstated the same events since. One that cannot
    /// be removed keeps no other from it.
    fn remove_unnamed(&self, written: &BTreeSet<String>) -> Option<PayloadsLeft> {
        if written.is_empty() {
            return None;
        }
        self.try_remove_unnamed(written)
            .unwrap_or_else(|why| self.left_of(written, why))
    }

    /// Does what [`remove_unnamed`](Self::remove_unnamed) does, failing
    /// before it removes any when the events cannot be read.
    fn try_remove_unnamed(
        &self,
        written: &BTreeSet<String>,
    ) -> Result<Option<PayloadsLeft>, StoreError> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let mut left: Option<PayloadsLeft> = None;
        for name in written.difference(&copy::named(&tx)?) {
            if let Err(e) = self.payloads.remove(name) {
                let new = || PayloadsLeft {
                    payloads: Vec::new(),
                    why: StoreError::Io(e),
                };
                left.get_or_insert_with(new).payloads.push(name.clone());
            }
        }

        Ok(left)
    }

    /// Those of `written` the payload store holds, none of them removed
    /// for `why`: an event may name one. All of them, where it cannot be
    /// listed.
    fn left_of(&self, written: &BTreeSet<String>, why: StoreError) -> Option<PayloadsLeft> {
        let held: Option<BTreeSet<String>> =
            self.payloads.names().ok().map(|n| n.into_iter().collect());
        let is_left = |name: &&String| held.as_ref().is_none_or(|held| held.contains(*name));
        let payloads: Vec<String> = written.iter().filter(is_left).cloned().collect();

        (!payloads.is_empty()).then_some(PayloadsLeft { payloads, why })
    }
}

/// What one backup restore writes, inside its transaction `tx`.
struct Reinstating<'t> {
    tx: &'t Transaction<'t>,
    copy: &'t Store,
    out: Out<'t>,
    inserts: Inserts<'t>,
    /// The payload names already given: those this store's events name
    /// or a purge has still to remove, and those of `written`.
    named: BTreeSet<String>,
    /// The names of the payloads this backup restore wrote.
    written: &'t mut BTreeSet<String>,
}

impl<'t> Reinstating<'t> {
    /// Ready to write what `copy` holds into `store`.
    fn begin(
        store: &'t Store,
        tx: &'t Transaction<'t>,
        copy: &'t Store,
        written: &'t mut BTreeSet<String>,
    ) -> Result<Self, StoreError> {
        let mut named = copy::named(tx)?;
        named.extend(purge::pending_payloads(tx)?);

        Ok(Self {
            tx,
            copy,
            out: Out {
                payloads: &store.payloads,
                threshold: store.threshold,
            },
            inserts: Inserts::prepare(tx)?,
            named,
            written,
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

    /// Appends `record` to `device`'s log, last, so its first event
    /// comes after all that was reinstated, and owes the audit log
    /// `owed` for that event.
    fn record(
        self,
        device: WriterId,
        record: &[NewEvent],
        owed: &[Owing],
    ) -> Result<Vec<Address>, StoreError> {
        let names = record.iter().map(|new| payload::name(&new.commitment_key));
        self.written.extend(names);

        let appended = self.out.append_chunk(self.tx, device, record, true)?;
        if let Some(act) = appended.first() {
            outbox::owe(self.tx, OwedBy::Act(*act), owed)?;
        }

        Ok(appended)
    }

    /// Reinstates the events of `range`, read from the copy a chunk at a
    /// time and each chained to the one before it, and their segments.
    fn range(&mut self, range: &Reinstate) -> Result<(), StoreError> {
        let writer = range.writer;
        refuse_unsupported(self.tx, writer)?;
        // Indexed, one of two writers of a slot puts the other out.
        if let Some(with) = slot_holder(self.tx, writer)? {
            return Err(StoreError::SlotHeld { writer, with });
        }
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
        let (content, commitment_key) = match (stored.content, stored.commitment_key) {
            (Some(content), Some(key)) => (content, key),
            (None, None) => return self.inserts.event(&header, hash, None),
            _ => {
                return Err(StoreError::Corrupt {
                    address: Some(header.address),
                    what: "its content and commitment key stand together".to_owned(),
                });
            }
        };
        let new = NewEvent {
            kind: header.kind,
            provenance: header.provenance.clone(),
            content,
            commitment_key,
            transcript_timestamp: stored.transcript_timestamp,
        };
        let canonical = canonical::encode(&new.content).map_err(StoreError::Encoding)?;
        if self.out.is_payload(&canonical) {
            self.name_payload(header.address, &new.commitment_key)?;
        }
        let body = self.out.kept(header.address, &new, canonical)?;
        self.inserts.event(&header, hash, Some((&new, &body)))?;

        indexing.add(header.address.seq, &new.content)
    }

    /// Gives the payload of the copy's event at `address` the name `key`
    /// makes. A copy crafted to overwrite a payload held here makes one
    /// already given.
    fn name_payload(&mut self, address: Address, key: &CommitmentKey) -> Result<(), StoreError> {
        let name = payload::name(key);
        if !self.named.insert(name.clone()) {
            return Err(StoreError::PayloadHeld { address });
        }
        self.written.insert(name);

        Ok(())
    }

    /// Stores the copy's segments of `range`, each cut to it and closed
    /// (REC-19), after closing the one its writer may have open here:
    /// only a log's newest segment is open.
    fn segments(&self, range: &Reinstate) -> Result<(), StoreError> {
        segment::close(self.tx, range.writer)?;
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
