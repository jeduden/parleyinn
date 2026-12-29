//! Purge (ADM-07, REC-17): the store's part of erasing the content of
//! address ranges. The caller decides what may be purged and builds the
//! act and tombstone events; the store makes the erasure one
//! transaction with their append, so a range is never erased without a
//! tombstone, nor a tombstone recorded for content that stays.
//!
//! What the transaction erases of each event: its content, its
//! commitment key, its preview, its payload reference and its
//! transcript timestamp. The event's row, header, commitment and hash
//! stay, so its writer's chain still checks (REC-10, REC-17); without
//! the key the commitment confirms no guess at the content. Each prompt
//! commitment whose `prompt_id` a purged event carries goes with it, and
//! each its caller names (SEC-31).
//!
//! What cannot be done inside the transaction is journalled in it and
//! finished after it, by [`Store::finish_purge`], which the next purge,
//! ingest or rebuild also runs when a crash cut the first attempt short
//! ([`Store::residue`] names what is left):
//! the search index's postings of the erased events, the payload files,
//! and, once both are gone, a checkpoint of the write-ahead logs and a
//! vacuum of both database files with SQLite's secure delete on, so no
//! free page, log frame or index segment keeps the content (SEC-14).

mod ends;
mod prompts;
mod residue;
mod scan;
mod unreferenced;

use std::collections::BTreeSet;

use record::event::EventKind;
use record::id::{Address, Seq, WriterId};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::Value;

pub use prompts::{HeldPromptCommitment, PromptCommitmentName};
pub use residue::Residue;
pub use scan::Scan;

use crate::outbox::{self, OwedBy, Owing};
use crate::payload::Payloads;
use crate::{NewEvent, Out, Store, StoreError, search_index, seq_of, source, sql};

/// The journal of what a purge still has to finish.
pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS purge_journal (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    target TEXT NOT NULL,
    UNIQUE (kind, target)
) STRICT;
";

const PAYLOAD: &str = "payload";
const INDEX: &str = "index";
const VACUUM: &str = "vacuum";
/// How many transcript sources a purge could not confirm and no command
/// has yet audited, as the one row's target: journalled in the purge's
/// own transaction and cleared only by
/// [`unconfirmed_audited`](Store::unconfirmed_audited), so neither a
/// finishing step nor an audit that fails loses the count (SEC-31, I6).
const UNCONFIRMED: &str = "unconfirmed";

/// A range of one writer's events to erase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Erase {
    pub writer: WriterId,
    pub first: Seq,
    pub last: Seq,
}

/// Events a purge could not read, by the store's own row number: a
/// damaged one may have lost its address too.
pub type Unread = BTreeSet<i64>;

/// How much a purge erased that lies in no range (SEC-31).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Beside {
    /// Prompt commitments, which lost their key.
    pub prompt_commitments: u64,
    /// Payloads no event references.
    pub unreferenced: u64,
}

/// The audit entries a purge owes, which erased this much beside its
/// ranges (OPS-07, ADM-07).
pub type OwedBeside<'a> = dyn Fn(Beside) -> Vec<Owing> + 'a;

/// What a purge did.
#[derive(Debug)]
pub struct Purged {
    /// The events appended with the erasure, in order.
    pub appended: Vec<Address>,
    /// How many events the ranges held.
    pub events: u64,
    /// How many prompt commitments lost their key.
    pub prompt_commitments: u64,
    /// How many payloads no event references it erased besides.
    pub unreferenced: u64,
    /// The events of the ranges, and the prompt matches, it could not
    /// read for the `prompt_id` they carry, and each event that stays
    /// whose payload it could not tell from one no event references.
    pub unread: Unread,
    /// What finishing the purge did straight after it.
    pub finished: Finished,
    /// Why a step of finishing it failed, if one did: the erasure stands,
    /// and the step stays journalled.
    pub finish_failure: Option<StoreError>,
}

/// What finishing a purge did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Finished {
    /// Payload files removed.
    pub payloads: u64,
    /// Events whose postings left the search index.
    pub postings: u64,
    /// Whether the logs were checkpointed and both files vacuumed; not
    /// when another connection held a log open, which leaves the
    /// vacuum for the next attempt.
    pub vacuumed: bool,
    /// Whether no step was left to finish.
    pub nothing: bool,
}

impl Store {
    /// Erases the content of `ranges` and appends `record` to `device`'s
    /// log in one transaction, then finishes the purge
    /// ([`finish_purge`](Self::finish_purge)). `record` holds the
    /// principal act and the tombstones; none of their content is
    /// searched.
    ///
    /// # Errors
    ///
    /// Fails, erasing and recording nothing, when SQLite does or an
    /// event of `record` has no canonical encoding. Once the erasure
    /// stands nothing fails it: a finishing step that does stays
    /// journalled, and [`Purged::finish_failure`] says why. The count of
    /// transcript sources the purge could not confirm stays journalled
    /// either way, until a command has audited it
    /// ([`unconfirmed`](Self::unconfirmed)).
    pub fn purge(
        &mut self,
        device: WriterId,
        record: &[NewEvent],
        ranges: &[Erase],
    ) -> Result<Purged, StoreError> {
        self.purge_unless_overtaken(device, record, ranges, &[], None, &|_| Vec::new())
    }

    /// [`purge`](Self::purge), erasing the prompt commitments `prompts`
    /// names too, in the same transaction. `scan` is the scan the copies
    /// among `ranges` were found by. The purge owes the audit log each
    /// entry `owed` gives, in that transaction too (OPS-07): by the
    /// principal act that `record` starts with, or, when it starts with
    /// none, by its own number among the store's purges.
    ///
    /// # Errors
    ///
    /// As [`purge`](Self::purge), and [`StoreError::Overtaken`], erasing
    /// and recording nothing, when the store gained an event since that
    /// `scan` has not read, or when the count of purges does not parse.
    pub fn purge_unless_overtaken(
        &mut self,
        device: WriterId,
        record: &[NewEvent],
        ranges: &[Erase],
        prompts: &[PromptCommitmentName],
        scan: Option<&Scan>,
        owed: &OwedBeside<'_>,
    ) -> Result<Purged, StoreError> {
        let (carried, mut unread) = self.carried_prompt_ids(ranges)?;
        let unreferenced = self.unreferenced_payloads()?;
        let to = Out {
            payloads: &self.payloads,
            threshold: self.threshold,
        };
        secure_delete(&self.conn)?;
        let (rehashes, unconfirmed) = source::purged::plan(&self.conn, ranges, self.transcripts)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if scan.map_or(Ok(false), |s| s.overtaken(&tx, &self.payloads))? {
            return Err(StoreError::Overtaken);
        }
        tx.execute_batch(SCHEMA)?;
        let mut events = 0;
        for range in ranges {
            events += erase(&tx, range)?;
            source::purged::mark(&tx, range)?;
        }
        source::purged::apply(&tx, &rehashes)?;
        let appended = if record.is_empty() {
            Vec::new()
        } else {
            to.append_chunk(&tx, device, record, true)?
        };
        let beside = Beside {
            prompt_commitments: prompts::forget(&tx, &carried, prompts)?,
            unreferenced: unreferenced.journal(&tx, &mut unread)?,
        };
        journal(&tx, VACUUM, "")?;
        journal_unconfirmed(&tx, unconfirmed)?;
        tx.execute(COUNT_PURGE, [])?;
        let act = record.first().zip(appended.first());
        let act = act.filter(|(event, _)| event.kind == EventKind::PrincipalAct);
        let by = match act {
            Some((_, act)) => OwedBy::Act(*act),
            None => OwedBy::Purge(purges(&tx)?),
        };
        outbox::owe(&tx, by, &owed(beside))?;
        tx.commit()?;
        let (finished, finish_failure) = match self.finish_purge() {
            Ok(finished) => (finished, None),
            Err(e) => (Finished::default(), Some(e)),
        };

        Ok(Purged {
            appended,
            events,
            prompt_commitments: beside.prompt_commitments,
            unreferenced: beside.unreferenced,
            unread,
            finished,
            finish_failure,
        })
    }

    /// This store, refusing with [`StoreError::Overtaken`] to append a
    /// transcript line or move an ingest position once another command
    /// has purged: an ingest that planned its lines before that purge
    /// would record a copy of what it erased, or a consumed-prefix hash
    /// over its bytes (SEC-31).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or the count of purges does not parse.
    pub fn refusing_after_a_purge(mut self) -> Result<Self, StoreError> {
        self.purges = Some(purges(&self.conn)?);

        Ok(self)
    }

    /// Finishes what a purge journalled and a crash may have cut short:
    /// the search index's postings of the erased events, the payload
    /// files, then the checkpoint and the vacuum. No step is left once
    /// it returns [`Finished::vacuumed`], and a store that never purged
    /// has nothing to finish. The count of
    /// [`unconfirmed`](Self::unconfirmed) sources is not its to clear.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a payload file cannot be removed; the
    /// step stays journalled for the next attempt.
    pub fn finish_purge(&mut self) -> Result<Finished, StoreError> {
        if !has_journal(&self.conn)? {
            return Ok(Finished {
                nothing: true,
                ..Finished::default()
            });
        }
        let nothing = !self
            .conn
            .query_row(HAS_STEPS, [UNCONFIRMED], |r| r.get::<_, bool>(0))?;
        let postings = self.finish_postings()?;
        let payloads = self.finish_payloads()?;
        let vacuumed = self.finish_vacuum()?;
        // A count that does not parse fails the finish, so the journal's
        // damage is audited as residue, but only once the erased events'
        // residue is cleared (SEC-31). The count itself stays: only the
        // command that audited it clears it.
        unconfirmed(&self.conn)?;

        Ok(Finished {
            payloads,
            postings,
            vacuumed,
            nothing,
        })
    }

    /// How many transcript sources a purge could not read to recompute
    /// their consumed-prefix hash, which then confirms nothing, and no
    /// command has yet audited (SEC-31, I6): those of every purge since
    /// the last [`unconfirmed_audited`](Self::unconfirmed_audited).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or the journalled count does not parse.
    pub fn unconfirmed(&self) -> Result<u64, StoreError> {
        if !has_journal(&self.conn)? {
            return Ok(0);
        }

        unconfirmed(&self.conn)
    }

    /// Takes `audited` off the journalled count of
    /// [`unconfirmed`](Self::unconfirmed) sources, once the audit log
    /// holds an entry for each. A command that fails or is killed
    /// between its audit and this call leaves them journalled, and the
    /// next audits them again: an unconfirmed source is audited at least
    /// once, never lost (I6).
    ///
    /// # Errors
    ///
    /// Fails, leaving the count as it was, when SQLite does or the
    /// journalled count does not parse.
    pub fn unconfirmed_audited(&mut self, audited: u64) -> Result<(), StoreError> {
        if audited == 0 {
            return Ok(());
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let left = unconfirmed(&tx)?.saturating_sub(audited);
        tx.execute(CLEAR_KIND, [UNCONFIRMED])?;
        if left > 0 {
            journal(&tx, UNCONFIRMED, &left.to_string())?;
        }

        Ok(tx.commit()?)
    }

    /// Whether a purge has steps still to finish, or sources it could
    /// not confirm still to audit.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn purge_pending(&self) -> Result<bool, StoreError> {
        if !has_journal(&self.conn)? {
            return Ok(false);
        }

        Ok(self
            .conn
            .query_row("SELECT count(*) FROM purge_journal", [], |r| {
                r.get::<_, bool>(0)
            })?)
    }

    /// The ranges whose search index postings a purge has still to take
    /// out, each `writer:first-last`, in writer and seq order: what a
    /// purge cut short before it finished leaves for its next attempt.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn unfinished_purges(&self) -> Result<Vec<String>, StoreError> {
        if !has_journal(&self.conn)? {
            return Ok(Vec::new());
        }
        let mut ranges: Vec<String> = journalled(&self.conn, INDEX)?
            .into_iter()
            .map(|(_, target)| target)
            .collect();
        ranges.sort_by_key(|r| parse_range(r).map(|(w, f, l)| (w.to_string(), f, l)));

        Ok(ranges)
    }

    /// Takes the journalled ranges out of the search index.
    fn finish_postings(&self) -> Result<u64, StoreError> {
        let mut count = 0;
        for (id, target) in journalled(&self.conn, INDEX)? {
            if let Some((writer, first, last)) = parse_range(&target) {
                count += search_index::remove(&self.conn, writer, first, last)?;
            }
            self.conn
                .execute("DELETE FROM purge_journal WHERE id = ?1", [id])?;
        }

        Ok(count)
    }

    /// Removes the journalled payload files.
    fn finish_payloads(&self) -> Result<u64, StoreError> {
        let mut count = 0;
        for (id, target) in journalled(&self.conn, PAYLOAD)? {
            let (name, _) = residue::payload_of(&target);
            self.payloads.remove(name).map_err(StoreError::Io)?;
            self.conn
                .execute("DELETE FROM purge_journal WHERE id = ?1", [id])?;
            count += 1;
        }

        Ok(count)
    }

    /// Checkpoints both logs and vacuums both files, once the steps
    /// before it are done.
    fn finish_vacuum(&mut self) -> Result<bool, StoreError> {
        let journalled = journalled(&self.conn, VACUUM)?;
        if journalled.is_empty() {
            return Ok(false);
        }
        secure_delete(&self.conn)?;
        self.conn.execute_batch("PRAGMA temp_store = MEMORY")?;
        let held_before = !checkpoint(&self.conn)?;
        for schema in schemas(&self.conn)?.iter().filter(|_| !held_before) {
            self.conn.execute_batch(&format!("VACUUM {schema}"))?;
        }
        if held_before || !checkpoint(&self.conn)? {
            return Ok(false);
        }
        self.conn.execute(CLEAR_KIND, [VACUUM])?;

        Ok(true)
    }
}

/// The statements the purge runs more than once, or that read best apart.
const CLEAR_KIND: &str = "DELETE FROM purge_journal WHERE kind = ?1";
const HAS_JOURNAL: &str = "SELECT count(*) FROM sqlite_master WHERE name = 'purge_journal'";
const HAS_STEPS: &str = "SELECT EXISTS (SELECT 1 FROM purge_journal WHERE kind != ?1)";
const JOURNAL_ROW: &str = "INSERT OR IGNORE INTO purge_journal (kind, target) VALUES (?1, ?2)";
const REFERENCES: &str = "SELECT payload, commitment_key, seq FROM events
    WHERE writer = ?1 AND seq BETWEEN ?2 AND ?3";
const ERASE: &str = "UPDATE events SET content = NULL, commitment_key = NULL, preview = NULL,
        payload = NULL, payload_size = NULL, transcript_timestamp = NULL
    WHERE writer = ?1 AND seq BETWEEN ?2 AND ?3";
const HAS_ADDRESSES: &str =
    "SELECT count(*) FROM sqlite_master WHERE name = 'worktree_match_addresses'";
const FORGET_MATCHES: &str = "DELETE FROM worktree_matches WHERE observation IN
    (SELECT observation FROM worktree_match_addresses WHERE writer = ?1 AND seq BETWEEN ?2 AND ?3)";
const HAS_FIELDS: &str =
    "SELECT count(*) FROM sqlite_master WHERE name = 'hook_observation_fields'";
const HAS_MATCHES: &str = "SELECT count(*) FROM sqlite_master WHERE name = 'worktree_matches'";
const FORGET_FIELDS: &str = "DELETE FROM hook_observation_fields WHERE observation IN
    (SELECT observation FROM worktree_match_addresses WHERE writer = ?1 AND seq BETWEEN ?2 AND ?3)";
const FORGET_ADDRESSES: &str =
    "DELETE FROM worktree_match_addresses WHERE writer = ?1 AND seq BETWEEN ?2 AND ?3";
/// How many purges the store recorded.
const PURGES: &str = "SELECT value FROM meta WHERE key = 'purges'";
const COUNT_PURGE: &str = "INSERT INTO meta (key, value) VALUES ('purges', '1')
    ON CONFLICT (key) DO UPDATE SET value = CAST(value AS INTEGER) + 1";

/// How many purges the store recorded, as `conn` reads it.
fn purges(conn: &Connection) -> Result<u64, StoreError> {
    let count: Option<String> = conn.query_row(PURGES, [], |r| r.get(0)).optional()?;

    count.map_or(Ok(0), |n| {
        n.parse().map_err(|_| StoreError::Corrupt {
            address: None,
            what: format!("count of purges {n:?}"),
        })
    })
}

/// The content of a row whose columns read `content` and `payload`, as
/// its encoding, its payload read from `payloads`; none when it is
/// damaged.
fn text_of(
    payloads: &Payloads,
    content: rusqlite::Result<Option<String>>,
    payload: rusqlite::Result<Option<String>>,
) -> Option<String> {
    match payload.ok()? {
        Some(name) => String::from_utf8(payloads.read(&name).ok()?).ok(),
        None => Some(content.ok()?.unwrap_or_default()),
    }
}

/// Fails with [`StoreError::Overtaken`] when the store recorded a purge
/// since it had recorded `planned` of them; with none, never.
pub(crate) fn since(conn: &Connection, planned: Option<u64>) -> Result<(), StoreError> {
    match planned {
        Some(planned) if purges(conn)? != planned => Err(StoreError::Overtaken),
        _ => Ok(()),
    }
}

impl StoreError {
    /// Whether another command changed what this one was planned on
    /// first, so nothing was done and its caller may plan it again.
    #[must_use]
    pub fn moved(&self) -> bool {
        matches!(self, Self::PositionMoved { .. } | Self::Overtaken)
    }
}

/// The ranges whose search index postings a purge has still to take
/// out, as `conn` reads them: each writer, first and last seq.
pub(crate) fn pending_ranges(conn: &Connection) -> Result<Vec<(WriterId, Seq, Seq)>, StoreError> {
    if !has_journal(conn)? {
        return Ok(Vec::new());
    }

    Ok(journalled(conn, INDEX)?
        .iter()
        .filter_map(|(_, target)| parse_range(target))
        .collect())
}

/// The names of the payloads a purge has still to remove, as `conn`
/// reads them.
pub(crate) fn pending_payloads(conn: &Connection) -> Result<Vec<String>, StoreError> {
    if !has_journal(conn)? {
        return Ok(Vec::new());
    }
    let pending = journalled(conn, PAYLOAD)?;

    let name = |target: &str| residue::payload_of(target).0.to_owned();

    Ok(pending.iter().map(|(_, target)| name(target)).collect())
}

/// Whether the store made the journal.
fn has_journal(conn: &Connection) -> Result<bool, StoreError> {
    Ok(conn.query_row(HAS_JOURNAL, [], |r| r.get::<_, bool>(0))?)
}

/// Journals `target` for a step of `kind`, once.
fn journal(conn: &Connection, kind: &str, target: &str) -> Result<(), StoreError> {
    conn.execute(JOURNAL_ROW, params![kind, target])?;

    Ok(())
}

/// Adds `count` to the journalled count of transcript sources no purge
/// could confirm.
fn journal_unconfirmed(conn: &Connection, count: u64) -> Result<(), StoreError> {
    if count == 0 {
        return Ok(());
    }
    let total = unconfirmed(conn)? + count;
    conn.execute(CLEAR_KIND, [UNCONFIRMED])?;

    journal(conn, UNCONFIRMED, &total.to_string())
}

/// The journalled count of transcript sources no purge could confirm.
/// A count that does not parse is the journal damaged, never a zero
/// (I6).
fn unconfirmed(conn: &Connection) -> Result<u64, StoreError> {
    let mut total = 0;
    for (_, count) in journalled(conn, UNCONFIRMED)? {
        total += count.parse::<u64>().map_err(|_| StoreError::Corrupt {
            address: None,
            what: format!("journalled count of unconfirmed sources {count:?}"),
        })?;
    }

    Ok(total)
}

/// The journalled targets of `kind`, with their ids, oldest first.
fn journalled(conn: &Connection, kind: &str) -> Result<Vec<(i64, String)>, StoreError> {
    let mut statement =
        conn.prepare("SELECT id, target FROM purge_journal WHERE kind = ?1 ORDER BY id")?;
    let rows = statement.query_map([kind], |r| Ok((r.get(0)?, r.get(1)?)))?;

    Ok(rows.collect::<Result<_, _>>()?)
}

/// Erases the events of `range` and journals what is left to finish;
/// returns how many events the range held.
fn erase(conn: &Connection, range: &Erase) -> Result<u64, StoreError> {
    let writer = range.writer.to_string();
    let (first, last) = (sql(range.first), sql(range.last));
    let mut statement = conn.prepare(REFERENCES)?;
    let rows = statement.query_map(params![writer, first, last], |r| {
        Ok((r.get(2)?, unreferenced::referenced_by(r)))
    })?;
    let held: Vec<(i64, Vec<String>)> = rows.collect::<Result<_, _>>()?;
    for (seq, names) in &held {
        let at = seq_of(*seq);
        let at = at.map(|seq| Address::new(range.writer, seq));
        for name in names {
            let target = at.map_or(name.clone(), |at| residue::payload_target(name, at));
            journal(conn, PAYLOAD, &target)?;
        }
    }
    matched_calls(conn, range)?;
    conn.execute(ERASE, params![writer, first, last])?;
    if !held.is_empty() {
        journal(conn, INDEX, &format!("{writer}:{first}-{last}"))?;
    }

    Ok(held.len() as u64)
}

/// Erases the worktree match of each tool call whose hook observation
/// event lies in `range`, by the address that event was appended at,
/// its agent id with it: its commit and tree ids would outlast the
/// purged run, and no match of an event outside `range` goes with it
/// (REC-27, ADM-07). The hook order and worktree digest of each start
/// or end observation and worktree match in `range` go the same way
/// (REC-28).
fn matched_calls(conn: &Connection, range: &Erase) -> Result<(), StoreError> {
    if !conn.query_row(HAS_ADDRESSES, [], |r| r.get::<_, bool>(0))? {
        return Ok(());
    }
    let bound = params![range.writer.to_string(), sql(range.first), sql(range.last)];
    if conn.query_row(HAS_MATCHES, [], |r| r.get::<_, bool>(0))? {
        conn.execute(FORGET_MATCHES, bound)?;
    }
    if conn.query_row(HAS_FIELDS, [], |r| r.get::<_, bool>(0))? {
        conn.execute(FORGET_FIELDS, bound)?;
    }
    conn.execute(FORGET_ADDRESSES, bound)?;

    Ok(())
}

/// Whether `event`, an address as text, lies in `range`.
fn names(event: &Value, range: &Erase) -> bool {
    let Some((writer, seq)) = event.as_str().and_then(|t| t.rsplit_once(':')) else {
        return false;
    };
    let seq = seq.parse::<u64>().ok().and_then(Seq::new);

    WriterId::parse(writer).ok() == Some(range.writer)
        && seq.is_some_and(|s| range.first <= s && s <= range.last)
}

/// The writer and seqs a journalled range names.
fn parse_range(target: &str) -> Option<(WriterId, Seq, Seq)> {
    let (writer, seqs) = target.split_once(':')?;
    let (first, last) = seqs.split_once('-')?;
    let seq = |text: &str| seq_of(text.parse().ok()?);

    Some((WriterId::parse(writer).ok()?, seq(first)?, seq(last)?))
}

/// Checkpoints and truncates the write-ahead log of the store and, when
/// attached, of the search index; whether neither was held open.
fn checkpoint(conn: &Connection) -> Result<bool, StoreError> {
    let mut whole = true;
    for schema in schemas(conn)? {
        let pragma = format!("PRAGMA {schema}.wal_checkpoint(TRUNCATE)");
        let busy: i64 = conn.query_row(&pragma, [], |r| r.get(0))?;
        whole &= busy == 0;
    }

    Ok(whole)
}

/// The databases the connection holds: the store, and the search index
/// when it is attached.
fn schemas(conn: &Connection) -> Result<Vec<&'static str>, StoreError> {
    let mut schemas = vec!["main"];
    if search_index::attached(conn)? {
        schemas.push(search_index::SCHEMA_NAME);
    }

    Ok(schemas)
}

/// Has SQLite overwrite the pages it frees, in every database the
/// connection holds (SEC-14).
fn secure_delete(conn: &Connection) -> Result<(), StoreError> {
    for schema in schemas(conn)? {
        conn.execute_batch(&format!("PRAGMA {schema}.secure_delete = ON"))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests;
