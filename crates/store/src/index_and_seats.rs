//! The store's search index, seats, writers, meta and closing appends.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use record::digest::RecordDigest;
use record::id::AddressRange;

/// A seat's row as SQLite returns it: its writer, seat, room and
/// certificate.
pub(crate) struct SeatRow([String; 4]);

/// The seat's row the first four columns of `r` hold.
pub(crate) fn seat_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SeatRow> {
    Ok(SeatRow([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]))
}

impl SeatRow {
    /// The seat the row holds.
    pub(crate) fn parse(self) -> Result<StoredSeat, StoreError> {
        let Self([writer, seat, room, certificate]) = self;
        let corrupt = |what: &str| StoreError::Corrupt {
            address: None,
            what: format!("seat {what}"),
        };

        Ok(StoredSeat {
            writer: WriterId::parse(&writer).map_err(|_| corrupt("writer"))?,
            seat: SeatId::parse(&seat).map_err(|_| corrupt("seat"))?,
            room: RoomId::parse(&room).map_err(|_| corrupt("room"))?,
            certificate: serde_json::from_str(&certificate).map_err(|_| corrupt("certificate"))?,
        })
    }
}

/// `held` without each event whose content a purge erased.
fn not_erased(held: Vec<(Seq, Option<Value>)>) -> Vec<(Seq, Value)> {
    held.into_iter()
        .filter_map(|(seq, content)| Some((seq, content?)))
        .collect()
}

impl Store {
    /// Derives the search index again from the record alone, in one
    /// transaction, and returns how many events it read (I10).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, when an event cannot be read, or when
    /// the store has no search index.
    pub fn rebuild_search_index(&mut self) -> Result<u64, StoreError> {
        if !search_index::exists(&self.conn)? {
            return Err(StoreError::NoIndex);
        }
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        let done = self.reindex();
        self.finish(done)
    }

    /// Empties the index and fills it from every writer's log, inside a
    /// transaction already begun.
    pub(crate) fn reindex(&self) -> Result<u64, StoreError> {
        self.reindex_into(&self.conn, &|| true)
    }

    /// Derives the search index from the record into the index tables
    /// `index` holds, cleared first, while `time_left` says time remains
    /// before each chunk of events: [`StoreError::Cancelled`] once it no
    /// longer does (ENG-03). Returns how many events it read.
    fn reindex_into(
        &self,
        index: &Connection,
        time_left: &dyn Fn() -> bool,
    ) -> Result<u64, StoreError> {
        search_index::clear(index)?;
        let mut count = 0;
        for writer in self.writers()? {
            // A writer with no event holds no slot, as when it was first
            // indexed (I10).
            let mut indexing = None;
            let mut after = 0;
            loop {
                if !time_left() {
                    return Err(StoreError::Cancelled);
                }
                let chunk =
                    self.supported_rows(writer, "AND seq > ?2", after, search_index::CHUNK)?;
                let Some(last) = chunk.last() else { break };
                after = sql(last.link.header.address.seq);
                let open = match indexing.as_mut() {
                    Some(open) => open,
                    None => indexing.insert(search_index::Indexing::open(index, writer)?),
                };
                index_chunk(open, &chunk)?;
                count += chunk.len() as u64;
            }
            if let Some(open) = indexing {
                open.done_to(u64::try_from(after).unwrap_or(0))?;
            }
        }

        Ok(count)
    }

    /// Searches the index (RCL-02): the hits `search` asks for, best
    /// first, under its deadline (SEC-04).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, when the store has no search index, or
    /// with [`StoreError::Cancelled`] when the deadline passes.
    pub fn search(&self, search: &Search<'_>) -> Result<Vec<Hit>, StoreError> {
        search_index::run(&self.conn, search, None)
    }

    /// [`search`](Self::search) over the matches `keep` keeps, chosen
    /// before the ranking cuts them (RCL-02).
    ///
    /// # Errors
    ///
    /// As [`search`](Self::search).
    pub fn search_where(
        &self,
        search: &Search<'_>,
        keep: &dyn Fn(Address) -> bool,
    ) -> Result<Vec<Hit>, StoreError> {
        search_index::run(&self.conn, search, Some(keep))
    }

    /// The writer labels `device`, a device seat's writer, assigned
    /// (RCL-08): derived from its assignment events alone.
    ///
    /// # Errors
    ///
    /// As [`contents`](Self::contents).
    pub fn writer_labels(
        &self,
        device: WriterId,
    ) -> Result<BTreeMap<WriterId, record::range::Label>, StoreError> {
        recall::labels(self, device)
    }

    /// The writers `device`'s certificate records name, in the order it
    /// recorded them.
    ///
    /// # Errors
    ///
    /// As [`contents`](Self::contents).
    pub fn certified_writers(&self, device: WriterId) -> Result<Vec<WriterId>, StoreError> {
        recall::certified(self, device)
    }

    /// The content of each event of kind `kind` in `writer`'s log, in seq
    /// order, with its seq: what a derivation over one kind of event
    /// reads without parsing the whole log. An event whose content was
    /// erased by a purge is left out.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, or when an event's content cannot be read
    /// back from the payload store or does not parse.
    pub fn contents(
        &self,
        writer: WriterId,
        kind: EventKind,
    ) -> Result<Vec<(Seq, Value)>, StoreError> {
        self.contents_and_erased(writer, kind).map(not_erased)
    }

    /// [`contents_and_erased`](Self::contents_and_erased) of each event
    /// whose own row holds its content whole: inline, or, for one in the
    /// payload store (REC-09), as its preview, where the content is at most
    /// [`payload::PREVIEW_BYTES`] long and has no `text`, which a preview
    /// shows alone. Every other is left out, so this serves only what
    /// derives from events that short: no payload is read, so none that is
    /// lost fails their read.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, or when an event's content does not parse.
    pub fn contents_in_log(
        &self,
        writer: WriterId,
        kind: EventKind,
    ) -> Result<Vec<(Seq, Option<Value>)>, StoreError> {
        recall::contents_in_log(self, writer, kind)
    }

    /// As [`Self::contents`], an event whose content was erased by a
    /// purge kept in its place with none: one read tells which events of
    /// the kind were purged.
    ///
    /// # Errors
    ///
    /// As [`Self::contents`].
    pub fn contents_and_erased(
        &self,
        writer: WriterId,
        kind: EventKind,
    ) -> Result<Vec<(Seq, Option<Value>)>, StoreError> {
        recall::contents(self, writer, kind)
    }

    /// The events of `writer` from `first` to `last`, in seq order, as
    /// the log holds them, none of their content read: a purge's plan
    /// and its tombstone read them.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a row does not parse.
    pub fn range_events(
        &self,
        writer: WriterId,
        first: Seq,
        last: Seq,
    ) -> Result<Vec<RangeEvent>, StoreError> {
        recall::range_events(&self.conn, writer, first, last)
    }

    /// Each event of `writer`'s log, in seq order: its seq, its record
    /// hash, its kind and whether a purge erased it, none of its content
    /// read. Two nodes hold the same event at an address when the hashes
    /// are the same (REC-10), which is how a backup restore tells what of
    /// a copy this node holds (ADM-06).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a row does not parse.
    pub fn hashes(&self, writer: WriterId) -> Result<Vec<HeldHash>, StoreError> {
        recall::hashes(&self.conn, writer)
    }

    /// The heads of `writer` that events of `device` cited, as pairs of
    /// the citing event's seq and the seq of the cited event of `writer`,
    /// in the order they were cited.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn citations(
        &self,
        device: WriterId,
        writer: WriterId,
    ) -> Result<Vec<(Seq, Seq)>, StoreError> {
        recall::citations(&self.conn, device, writer)
    }

    /// The heads of other writers the events of `writer` from `first` to
    /// `last` cite (REC-10), each with the seq of the event citing it, in
    /// seq order: what a backup restore of that range needs held here
    /// (ADM-06).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a row does not parse.
    pub fn cited_heads(
        &self,
        writer: WriterId,
        first: Seq,
        last: Seq,
    ) -> Result<Vec<(Seq, SeenHead)>, StoreError> {
        recall::cited_heads(&self.conn, writer, first, last)
    }

    /// The kind, provenance class and transcript timestamp of the event
    /// at `address`, and whether a purge erased it.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or the row does not parse.
    pub fn event_facts(&self, address: Address) -> Result<Option<EventFacts>, StoreError> {
        recall::event_facts(&self.conn, address)
    }

    /// How many events of each of `named` the store holds and a purge
    /// erased, where any is.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn erased_among(
        &self,
        named: &BTreeSet<AddressRange>,
    ) -> Result<BTreeMap<AddressRange, usize>, StoreError> {
        recall::erased_among(&self.conn, named)
    }

    /// The seqs of the events of `range` the store holds and a purge
    /// erased, in order.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn erased_in(&self, range: &AddressRange) -> Result<Vec<Seq>, StoreError> {
        recall::erased_in(&mut self.conn.prepare(recall::ERASED)?, range)
    }

    /// The counts of the events `reach` reaches (`stat_list`).
    ///
    /// # Errors
    ///
    /// As [`contents`](Self::contents).
    pub fn stats(&self, reach: &RecallReach) -> Result<Stats, StoreError> {
        recall::stats(self, reach)
    }

    /// The search index's canonical digest (§8.3): the same for any two
    /// stores that hold the same writer logs, however they came to
    /// hold them.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or the store has no search index.
    pub fn search_index_digest(&self) -> Result<RecordDigest, StoreError> {
        if !search_index::exists(&self.conn)? {
            return Err(StoreError::NoIndex);
        }

        search_index::digest(&self.conn)
    }

    /// The schema objects the store holds that this build does not
    /// ship, as `schema.name` (ADM-09).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn foreign_schema_objects(&self) -> Result<Vec<String>, StoreError> {
        integrity::foreign(&self.conn)
    }

    /// Whether the search index ranks as a new index does (ADM-09): no
    /// ranking function was set in its configuration.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or the store has no search index.
    pub fn search_index_ranking_is_shipped(&self) -> Result<bool, StoreError> {
        if !search_index::exists(&self.conn)? {
            return Err(StoreError::NoIndex);
        }

        integrity::ranking_is_shipped(&self.conn)
    }

    /// Whether the search index holds what the record derives (ADM-09,
    /// I10): the index derived again from the record alone, into an
    /// index in memory, has the canonical digest of the one the store
    /// keeps. The entries of the events inside a pending purge's ranges
    /// are left out of both digests: the purge's residue stays in the
    /// index until it is finished ([`Store::residue`] names
    /// those ranges). Everything is read in one read transaction, which
    /// takes no write lock: live ingest and the hook handlers append
    /// meanwhile (I9). `time_left` is asked before each chunk of events.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, when an event cannot be read, when the
    /// store has no search index, or with [`StoreError::Cancelled`] once
    /// `time_left` says the time is up (ENG-03).
    pub fn search_index_is_derived(
        &self,
        time_left: &dyn Fn() -> bool,
    ) -> Result<bool, StoreError> {
        if !search_index::exists(&self.conn)? {
            return Err(StoreError::NoIndex);
        }
        self.conn.execute_batch("BEGIN DEFERRED")?;
        let compared = purge::pending_ranges(&self.conn).and_then(|pending| {
            let kept = search_index::digest_outside(&self.conn, &pending)?;
            let index = search_index::in_memory()?;
            self.reindex_into(&index, time_left)?;
            Ok(search_index::digest_outside(&index, &pending)? == kept)
        });
        let _ = self.conn.execute_batch("ROLLBACK");

        compared
    }

    /// The writers whose events the search index leaves out, because
    /// another writer's id holds their slot.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or an id does not parse.
    pub fn search_index_unindexed_writers(&self) -> Result<Vec<WriterId>, StoreError> {
        search_index::unindexed_writers(&self.conn)?
            .iter()
            .map(|text| {
                WriterId::parse(text).map_err(|_| StoreError::Corrupt {
                    address: None,
                    what: format!("writer id {text:?}"),
                })
            })
            .collect()
    }

    /// The other writer that holds the search index slot `writer` would
    /// take: the index holds the events of one of the two alone
    /// ([`search_index::slot_of`]). None while no writer, or
    /// `writer` itself, holds the slot.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, when the id that holds it does not parse
    /// or when the store has no search index.
    pub fn search_index_slot_holder(
        &self,
        writer: WriterId,
    ) -> Result<Option<WriterId>, StoreError> {
        if !search_index::exists(&self.conn)? {
            return Err(StoreError::NoIndex);
        }

        search_index::slot_holder(&self.conn, writer)
    }

    /// The events the search index leaves out (REC-11, I6): a writer
    /// whose slot another holds, and a writer from seq 2^28 on.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or an id does not parse.
    pub fn search_index_gaps(&self) -> Result<Vec<IndexGap>, StoreError> {
        search_index::gaps(&self.conn, &self.newest_seqs()?)
    }

    /// The gaps of the search index not yet reported.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, an id does not parse or the store has no
    /// search index.
    pub fn unreported_search_index_gaps(&self) -> Result<Vec<IndexGap>, StoreError> {
        search_index::unreported(&self.conn, self.search_index_gaps()?)
    }

    /// Notes that `gaps` were reported, so the next ingest does not
    /// report them again.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or the store has no search index.
    pub fn mark_search_index_gaps_reported(&self, gaps: &[IndexGap]) -> Result<(), StoreError> {
        search_index::mark_reported(&self.conn, gaps)
    }

    /// Takes back the note that `gaps` were reported, for the ones whose
    /// report did not reach the audit log.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or the store has no search index.
    pub fn unmark_search_index_gaps_reported(&self, gaps: &[IndexGap]) -> Result<(), StoreError> {
        search_index::unmark_reported(&self.conn, gaps)
    }

    /// The schema version this store was made with (ADM-05, ADM-11).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or the version does not parse.
    pub fn schema_version(&self) -> Result<u32, StoreError> {
        let version: String = self.conn.query_row(VERSION, [], |r| r.get(0))?;

        version.parse().map_err(|_| StoreError::Corrupt {
            address: None,
            what: format!("schema_version {version:?}"),
        })
    }

    /// Checks the store's schema version, header field set and encoding
    /// against this parinn's (§8.3, ADM-05).
    pub(crate) fn check_format(&self) -> Result<(), StoreError> {
        let found = self.schema_version()?;
        if found > SCHEMA_VERSION {
            return Err(StoreError::Newer { found });
        }
        if found < SCHEMA_VERSION {
            return Err(StoreError::Older { found });
        }
        for (key, want) in [
            ("header_field_set", FIELD_SET),
            ("header_encoding", ENCODING),
        ] {
            let found = self.meta(key)?.unwrap_or_default();
            if found != want {
                return Err(StoreError::Format {
                    key: key.to_owned(),
                    found,
                });
            }
        }

        Ok(())
    }

    /// Runs `read` on one snapshot of the store: every read it makes
    /// sees the store as it stood when the snapshot began, whatever
    /// another connection appends meanwhile. In a transaction this
    /// connection has open, `read` runs in that one and none is begun
    /// nor ended: it already fixes what `read` sees, its own writes
    /// among them, and SQLite nests no transaction.
    ///
    /// # Errors
    ///
    /// Fails when SQLite cannot begin or end the snapshot, or with what
    /// `read` fails with.
    pub fn snapshot<T>(
        &self,
        read: impl FnOnce(&Self) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        if !self.conn.is_autocommit() {
            return read(self);
        }
        self.conn.execute_batch("BEGIN DEFERRED")?;
        // The snapshot is fixed by the first read.
        let begun = self.conn.query_row(HAS_META, [], |r| r.get::<_, bool>(0));
        let out = begun.map_err(StoreError::from).and_then(|_| read(self));
        self.conn.execute_batch("COMMIT")?;

        out
    }

    /// The value `meta` holds under `key`.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn meta(&self, key: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    /// Records a seat.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, its writer or seat already recorded.
    pub fn add_seat(&mut self, seat: &StoredSeat) -> Result<(), StoreError> {
        insert_seat(&self.conn, seat)
    }

    /// Records `seat` and appends `new_events` to `writer`, in one
    /// immediate transaction: both land, or neither does.
    ///
    /// # Errors
    ///
    /// Fails, recording nothing, when SQLite does, when the seat is
    /// already recorded, or when a new event's content has no canonical
    /// encoding.
    pub fn add_seat_and_append(
        &mut self,
        seat: &StoredSeat,
        writer: WriterId,
        new_events: &[NewEvent],
    ) -> Result<Vec<Address>, StoreError> {
        self.add_seat_and_append_each(seat, &[(writer, new_events)])
    }

    /// Records `seat` and appends each writer's events of `appends`, in
    /// that order and in one immediate transaction: all land, or none
    /// does.
    ///
    /// # Errors
    ///
    /// As [`add_seat_and_append`](Self::add_seat_and_append).
    pub fn add_seat_and_append_each(
        &mut self,
        seat: &StoredSeat,
        appends: &[(WriterId, &[NewEvent])],
    ) -> Result<Vec<Address>, StoreError> {
        let out = Out {
            payloads: &self.payloads,
            threshold: self.threshold,
        };
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        insert_seat(&tx, seat)?;
        let mut addresses = Vec::new();
        for (writer, new_events) in appends {
            addresses.extend(out.append_chunk(&tx, *writer, new_events, true)?);
        }
        tx.commit()?;

        Ok(addresses)
    }

    /// The seat `writer` belongs to.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or the row does not parse.
    pub fn seat(&self, writer: WriterId) -> Result<Option<StoredSeat>, StoreError> {
        Ok(self
            .seat_rows("WHERE writer = ?1", &writer.to_string())?
            .pop())
    }

    /// Every seat, by writer id.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a row does not parse.
    pub fn seats(&self) -> Result<Vec<StoredSeat>, StoreError> {
        self.seat_rows("WHERE ?1 = ?1", "")
    }

    /// How many seats the store holds, with none of them parsed.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn seat_count(&self) -> Result<i64, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT count(*) FROM seats", [], |r| r.get(0))?)
    }

    fn seat_rows(&self, filter: &str, arg: &str) -> Result<Vec<StoredSeat>, StoreError> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT writer, seat, room, certificate FROM seats {filter} ORDER BY writer"
        ))?;
        let rows = statement.query_map([arg], seat_row)?;
        rows.map(|row| row?.parse()).collect()
    }

    /// The device seats, by writer id: each seat whose certificate names
    /// that seat kind, its signatures unchecked. No run seat is parsed, as
    /// a hook handler reads these and a store holds a run seat for every
    /// run (NFR-02).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, when a device seat's row does not parse or
    /// when any seat's certificate is no JSON, which hides its seat kind.
    pub fn device_seats(&self) -> Result<Vec<StoredSeat>, StoreError> {
        self.seat_rows(&format!("WHERE {IS_DEVICE} IS NOT 0 AND ?1 = ?1"), "")
    }

    /// The writers of the seats in `room` that are no device seats, by
    /// writer id, their certificates unread but for the seat kind.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, when the writer id of a run seat does not
    /// parse or when the certificate of any seat in `room` is no JSON,
    /// which hides its seat kind (I6).
    pub fn run_seat_writers(&self, room: RoomId) -> Result<Vec<WriterId>, StoreError> {
        let mut statement = self.conn.prepare(&format!(
            "SELECT writer, {IS_DEVICE} FROM seats WHERE room = ?1 ORDER BY writer"
        ))?;
        let rows = statement.query_map([room.to_string()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<bool>>(1)?))
        })?;
        let mut writers = Vec::new();
        for row in rows {
            match row? {
                (writer, Some(false)) => writers.push(writer_id(&writer)?),
                (_, Some(true)) => {}
                (_, None) => {
                    return Err(StoreError::Corrupt {
                        address: None,
                        what: "seat certificate".to_owned(),
                    });
                }
            }
        }

        Ok(writers)
    }

    /// Every writer with an event or a seat, by writer id.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or an id does not parse.
    pub fn writers(&self) -> Result<Vec<WriterId>, StoreError> {
        let mut statement = self
            .conn
            .prepare("SELECT writer FROM events UNION SELECT writer FROM seats ORDER BY 1")?;
        let rows = statement.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|row| writer_id(&row?)).collect()
    }

    /// Appends `new_events` to `writer`'s log, a hundred to an immediate
    /// transaction, and closes the segment they end in the last: the
    /// core's append. Each transaction reads the writer's newest event,
    /// numbers and chains its events after it, and has its first event
    /// cite every other writer's head that advanced since the writer
    /// last cited it. Content above the payload threshold goes to the
    /// payload store first. Returns the new events' addresses.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, when a new event's content has no canonical
    /// encoding, when a payload cannot be written, when the writer runs
    /// out of seqs, or when it holds a segment of an unsupported version.
    /// The transaction the failure falls in is rolled back; those before
    /// it stay.
    pub fn append(
        &mut self,
        writer: WriterId,
        new_events: &[NewEvent],
    ) -> Result<Vec<Address>, StoreError> {
        self.append_closing(writer, new_events, true)
    }

    /// Appends `new_events` to `writer`'s log as [`append`](Self::append)
    /// does, leaving the segment they end in open, for the writer to
    /// close later (REC-19).
    ///
    /// # Errors
    ///
    /// As [`append`](Self::append).
    pub fn append_open(
        &mut self,
        writer: WriterId,
        new_events: &[NewEvent],
    ) -> Result<Vec<Address>, StoreError> {
        self.append_closing(writer, new_events, false)
    }

    /// Whether `writer`'s log holds an event of `kind` whose content
    /// `same` takes.
    ///
    /// # Errors
    ///
    /// As [`contents`](Self::contents): an event whose content cannot be
    /// read may be the one looked for (I6).
    pub fn holds_event(
        &self,
        writer: WriterId,
        kind: EventKind,
        same: &dyn Fn(&Value) -> bool,
    ) -> Result<bool, StoreError> {
        let held = self.contents(writer, kind)?;

        Ok(held.iter().any(|(_, content)| same(content)))
    }

    /// Appends `new` to `writer`'s log unless an event of its kind there
    /// already holds content `same` takes, in one transaction, so two
    /// processes never append it twice. Returns its address when it did.
    ///
    /// # Errors
    ///
    /// As [`append`](Self::append) and [`holds_event`](Self::holds_event).
    pub fn append_once(
        &mut self,
        writer: WriterId,
        new: NewEvent,
        same: &dyn Fn(&Value) -> bool,
    ) -> Result<Option<Address>, StoreError> {
        let to = Out {
            payloads: &self.payloads,
            threshold: self.threshold,
        };
        // The store is read inside the transaction, so both borrow it;
        // none other is open, as this call alone holds the store.
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        if self.holds_event(writer, new.kind, same)? {
            return Ok(None);
        }
        let added = to.append_chunk(&tx, writer, &[new], true)?;
        tx.commit()?;

        Ok(added.first().copied())
    }

    fn append_closing(
        &mut self,
        writer: WriterId,
        new_events: &[NewEvent],
        close: bool,
    ) -> Result<Vec<Address>, StoreError> {
        let mut out = Vec::with_capacity(new_events.len());
        let chunks = new_events.chunks(BATCH).count();
        let to = Out {
            payloads: &self.payloads,
            threshold: self.threshold,
        };
        for (n, chunk) in new_events.chunks(BATCH).enumerate() {
            let tx = self
                .conn
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            out.extend(to.append_chunk(&tx, writer, chunk, close && n + 1 == chunks)?);
            tx.commit()?;
        }

        Ok(out)
    }

    /// Refuses the part of `offered`, a history brought in from elsewhere,
    /// that differs from an event this store holds at the same (writer,
    /// seq): the first head seen wins, so the held events stay as they
    /// are and the offered ones are never stored as events. Each fork is
    /// recorded once, by writer, seq range and the two digests, and
    /// returned, recorded before or not, for the caller to audit and
    /// count each refusal (PEER-10, REC-21, I1, I6).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, a held writer holds a segment of an unsupported
    /// format version, or a held row does not parse.
    pub fn refuse_forks(&mut self, offered: &[Link]) -> Result<Vec<Fork>, StoreError> {
        let mut writers: Vec<WriterId> = offered.iter().map(|l| l.header.address.writer).collect();
        writers.sort();
        writers.dedup();
        let mut held = Vec::new();
        for writer in writers {
            held.extend(self.log(writer)?.into_iter().map(|s| s.link));
        }
        let forks = record::fork::find(&held, offered);
        if forks.is_empty() {
            return Ok(forks);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(refusal::SCHEMA)?;
        refusal::record(&tx, &forks)?;
        tx.commit()?;

        Ok(forks)
    }

    /// Every fork this store refused, by writer then first seq (PEER-10).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a row does not parse.
    pub fn refused_forks(&self) -> Result<Vec<Fork>, StoreError> {
        refusal::all(&self.conn)
    }
}

/// Whether a seat's certificate names the device seat kind; null when it
/// is no JSON, which hides the kind. A reader of either kind of seat then
/// fails on that row, rather than missing it (I6).
const IS_DEVICE: &str = "CASE WHEN json_valid(certificate)
    THEN json_extract(certificate, '$.seat_kind') IS 'device' END";

/// The writer id a row holds as `text`.
fn writer_id(text: &str) -> Result<WriterId, StoreError> {
    WriterId::parse(text).map_err(|_| StoreError::Corrupt {
        address: None,
        what: format!("writer id {text:?}"),
    })
}
