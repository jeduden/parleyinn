//! What recall reads of the record beyond one event (RCL-05, RCL-08,
//! RCL-01): the writer labels a node's device seat assigned, and the
//! counts `stat_list` gives within a recall scope. Both are functions of
//! the record alone (I10): nothing here is stored.

use std::collections::{BTreeMap, BTreeSet};

use record::commitment::Commitment;
use record::digest::RecordDigest;
use record::event::{EventKind, Provenance};
use record::id::{Address, AddressRange, RoomId, Seq, WriterId};
use record::range::Label;
use rusqlite::{Connection, OptionalExtension, Statement, params};
use serde_json::Value;

use crate::{SeenHead, Store, StoreError, source};

/// The events a recall scope reaches: the writers of some rooms, or
/// some writers whatever their rooms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecallReach {
    Writers(Vec<WriterId>),
    Rooms(Vec<RoomId>),
}

/// The counts within a recall scope (`stat_list`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
    pub events: u64,
    pub recalls: u64,
    pub compactions: u64,
}

/// The writer labels the assignment events of `device`, a device
/// seat's writer, give: an assignment's label is `A` and its rank among
/// that writer's assignment events, so no two writers share one. A
/// writer assigned twice keeps its first. An assignment whose content
/// was removed still takes its rank.
pub(crate) fn labels(
    store: &Store,
    device: WriterId,
) -> Result<BTreeMap<WriterId, Label>, StoreError> {
    let assignments = contents(store, device, EventKind::WriterLabel)?;
    let mut out = BTreeMap::new();
    for (rank, (_, content)) in (1u32..).zip(assignments) {
        let writer = content.as_ref().and_then(writer_in);
        if let (Some(writer), Some(label)) = (writer, Label::new(rank)) {
            out.entry(writer).or_insert(label);
        }
    }

    Ok(out)
}

/// The writers the certificate records of `device` name, in the order
/// the device seat recorded them (PRV-11).
pub(crate) fn certified(store: &Store, device: WriterId) -> Result<Vec<WriterId>, StoreError> {
    let records = store.contents(device, EventKind::CertificateRecord)?;

    Ok(records
        .iter()
        .filter_map(|(_, content)| writer_in(content))
        .collect())
}

/// The writer `content` names.
fn writer_in(content: &Value) -> Option<WriterId> {
    WriterId::parse(content["writer"].as_str()?).ok()
}

/// The content of each event of kind `kind` in `writer`'s log, in seq
/// order, with its seq, read back from the payload store when it lies
/// there (REC-09); none for one a purge erased. One that cannot be read
/// back fails the whole read, as a quarantine in force may derive from
/// it (I5, I6).
pub(crate) fn contents(
    store: &Store,
    writer: WriterId,
    kind: EventKind,
) -> Result<Vec<(Seq, Option<Value>)>, StoreError> {
    contents_by(store, CONTENTS, writer, kind)
}

/// [`contents`] of each event whose own row holds its content whole:
/// inline, or, for one in the payload store, as a preview that cuts none
/// of it. No payload is read, so none that is lost fails the read.
pub(crate) fn contents_in_log(
    store: &Store,
    writer: WriterId,
    kind: EventKind,
) -> Result<Vec<(Seq, Option<Value>)>, StoreError> {
    contents_by(store, CONTENTS_IN_LOG, writer, kind)
}

/// The contents `sql` selects, which is [`CONTENTS`] or
/// [`CONTENTS_IN_LOG`].
fn contents_by(
    store: &Store,
    sql: &str,
    writer: WriterId,
    kind: EventKind,
) -> Result<Vec<(Seq, Option<Value>)>, StoreError> {
    let mut statement = store.conn.prepare(sql)?;
    let args = [writer.to_string(), kind.as_str().to_owned()];
    let rows = statement.query_map(args, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (seq, inline, payload): (i64, Option<String>, Option<String>) = row?;
        let seq = crate::seq_of(seq).ok_or_else(|| StoreError::Corrupt {
            address: None,
            what: format!("seq {seq} of writer {writer}"),
        })?;
        let content = store.content(Address::new(writer, seq), inline, payload.as_deref())?;
        out.push((seq, content));
    }

    Ok(out)
}

/// The statements recall reads the record with, apart from their calls.
const CONTENTS: &str = "SELECT seq, content, payload FROM events
    WHERE writer = ?1 AND kind = ?2 ORDER BY seq";
/// A preview is its content's encoding, or the content's `text` alone,
/// so it holds the content whole when it is as long as the payload.
const CONTENTS_IN_LOG: &str = "SELECT seq, coalesce(content, preview), NULL FROM events
    WHERE writer = ?1 AND kind = ?2
        AND (payload IS NULL OR payload_size = length(CAST(preview AS BLOB))) ORDER BY seq";
const RANGE: &str = "SELECT seq, kind, provenance, commitment,
        content IS NULL AND commitment_key IS NULL AND payload IS NULL
    FROM events WHERE writer = ?1 AND seq BETWEEN ?2 AND ?3 ORDER BY seq";
/// A row of [`RANGE`]: seq, kind, provenance, commitment, erased.
type RangeRow = (i64, String, String, String, bool);
const CITATIONS: &str = "SELECT seq, other_seq FROM event_heads
    WHERE writer = ?1 AND other_writer = ?2 ORDER BY seq";
const CITED_HEADS: &str = "SELECT seq, other_writer, other_seq, other_hash FROM event_heads
    WHERE writer = ?1 AND seq BETWEEN ?2 AND ?3 ORDER BY seq, other_writer";
const HASHES: &str = "SELECT seq, hash, kind,
        content IS NULL AND commitment_key IS NULL AND payload IS NULL
    FROM events WHERE writer = ?1 ORDER BY seq";

/// What a range of one writer's log shows without its content: each
/// event's kind, provenance class, commitment and whether a purge erased
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeEvent {
    pub seq: Seq,
    pub kind: EventKind,
    pub provenance: Provenance,
    pub commitment: Commitment,
    /// Its content, commitment key and payload are all gone.
    pub erased: bool,
}

/// The events of `writer` from `first` to `last`, in seq order, as the
/// log holds them: none of their content is read.
pub(crate) fn range_events(
    conn: &Connection,
    writer: WriterId,
    first: Seq,
    last: Seq,
) -> Result<Vec<RangeEvent>, StoreError> {
    let mut statement = conn.prepare(RANGE)?;
    let args = rusqlite::params![writer.to_string(), crate::sql(first), crate::sql(last)];
    let rows = statement.query_map(args, |r| -> rusqlite::Result<RangeRow> {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    })?;
    let corrupt = |what: &str| StoreError::Corrupt {
        address: None,
        what: format!("{what} of an event of writer {writer}"),
    };
    rows.map(|row| {
        let (seq, kind, provenance, commitment, erased) = row?;
        Ok(RangeEvent {
            seq: crate::seq_of(seq).ok_or_else(|| corrupt("seq"))?,
            kind: EventKind::parse(&kind).ok_or_else(|| corrupt("kind"))?,
            provenance: Provenance::parse(&provenance).ok_or_else(|| corrupt("provenance"))?,
            commitment: Commitment::from_text(&commitment).map_err(|_| corrupt("commitment"))?,
            erased,
        })
    })
    .collect()
}

/// What one event of a writer's log is told apart by, without its
/// content: its seq and record hash, its kind and whether a purge erased
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldHash {
    pub seq: Seq,
    /// Its record hash, which covers its header and every event before it.
    pub hash: RecordDigest,
    pub kind: EventKind,
    /// Its content, commitment key and payload are all gone.
    pub erased: bool,
}

/// Each event of `writer`'s log, in seq order, by its record hash: none
/// of their content is read.
pub(crate) fn hashes(conn: &Connection, writer: WriterId) -> Result<Vec<HeldHash>, StoreError> {
    let mut statement = conn.prepare(HASHES)?;
    let rows = statement.query_map([writer.to_string()], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, bool>(3)?,
        ))
    })?;
    rows.map(|row| {
        let (seq, hash, kind, erased) = row?;
        let seq = crate::seq_of(seq).ok_or_else(|| StoreError::Corrupt {
            address: None,
            what: format!("seq {seq} of writer {writer}"),
        })?;
        let address = Some(Address::new(writer, seq));
        Ok(HeldHash {
            seq,
            hash: RecordDigest::from_text(&hash).map_err(|error| StoreError::Digest {
                address,
                error: Box::new(error),
            })?,
            kind: EventKind::parse(&kind).ok_or_else(|| StoreError::Corrupt {
                address,
                what: "kind".to_owned(),
            })?,
            erased,
        })
    })
    .collect()
}

/// What an event shows of itself that a quarantine selector reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventFacts {
    pub kind: EventKind,
    pub provenance: Provenance,
    /// The transcript timestamp, kept as metadata (REC-12); none when the
    /// line carried none or a purge erased it.
    pub timestamp: Option<String>,
    /// Its content, commitment key and payload are all gone.
    pub erased: bool,
}

/// Selects the seqs of a writer's events between two that a purge erased.
pub(crate) const ERASED: &str = "SELECT seq FROM events WHERE writer = ?1 AND seq BETWEEN ?2 AND ?3
    AND content IS NULL AND commitment_key IS NULL AND payload IS NULL ORDER BY seq";

/// The seqs of the events of `range` that are there and a purge erased,
/// in order, as `statement`, of [`ERASED`], selects them.
pub(crate) fn erased_in(
    statement: &mut Statement<'_>,
    range: &AddressRange,
) -> Result<Vec<Seq>, StoreError> {
    let (first, last) = (crate::sql(range.first.seq), crate::sql(range.last));
    let rows = statement.query_map(params![range.first.writer.to_string(), first, last], |r| {
        r.get(0)
    })?;
    let seqs: Vec<i64> = rows.collect::<Result<_, _>>()?;

    seqs.into_iter().map(read_seq).collect()
}

/// The seq stored as `n`.
fn read_seq(n: i64) -> Result<Seq, StoreError> {
    crate::seq_of(n).ok_or_else(|| StoreError::Corrupt {
        address: None,
        what: format!("seq {n}"),
    })
}

/// How many events of each of `named` are there and a purge erased, where
/// any is. An ingest asks for all a line names, and a line may name any
/// number of ranges of one log, so each log is read once for them all
/// (NFR-04).
pub(crate) fn erased_among(
    conn: &Connection,
    named: &BTreeSet<AddressRange>,
) -> Result<BTreeMap<AddressRange, usize>, StoreError> {
    if named.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut statement = conn.prepare(ERASED)?;
    let alone = |range: &AddressRange| range.first.seq == range.last;
    // From the first event any range of a log begins at to the last one.
    let mut whole: BTreeMap<WriterId, AddressRange> = BTreeMap::new();
    for range in named.iter().filter(|r| !alone(r)) {
        let of_log = whole.entry(range.first.writer).or_insert(*range);
        of_log.last = of_log.last.max(range.last);
    }
    let mut gone = BTreeMap::new();
    for (writer, range) in &whole {
        gone.insert(*writer, erased_in(&mut statement, range)?);
    }
    let mut erased = BTreeMap::new();
    for range in named {
        let found = match gone.get(&range.first.writer).filter(|_| !alone(range)) {
            Some(seqs) => {
                let before = seqs.partition_point(|s| *s < range.first.seq);
                seqs.partition_point(|s| *s <= range.last) - before
            }
            None => erased_in(&mut statement, range)?.len(),
        };
        erased.extend((found > 0).then_some((*range, found)));
    }

    Ok(erased)
}

/// The facts of the event at `address`; none when it is not there.
pub(crate) fn event_facts(
    conn: &Connection,
    address: Address,
) -> Result<Option<EventFacts>, StoreError> {
    let row = conn
        .query_row(
            "SELECT kind, provenance, transcript_timestamp,
                    content IS NULL AND commitment_key IS NULL AND payload IS NULL
             FROM events WHERE writer = ?1 AND seq = ?2",
            rusqlite::params![address.writer.to_string(), crate::sql(address.seq)],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, bool>(3)?,
                ))
            },
        )
        .optional()?;
    let corrupt = |what: &str| StoreError::Corrupt {
        address: Some(address),
        what: what.to_owned(),
    };

    row.map(|(kind, provenance, timestamp, erased)| {
        Ok(EventFacts {
            kind: EventKind::parse(&kind).ok_or_else(|| corrupt("kind"))?,
            provenance: Provenance::parse(&provenance).ok_or_else(|| corrupt("provenance"))?,
            timestamp,
            erased,
        })
    })
    .transpose()
}

/// The heads of `writer` that events of `device` cited, as pairs of the
/// citing event's seq and the seq of `writer`'s event it cited, in the
/// order they were cited: the causal order of the two logs (PRV-12).
pub(crate) fn citations(
    conn: &Connection,
    device: WriterId,
    writer: WriterId,
) -> Result<Vec<(Seq, Seq)>, StoreError> {
    let mut statement = conn.prepare(CITATIONS)?;
    let args = [device.to_string(), writer.to_string()];
    let rows = statement.query_map(args, |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (citing, cited) = row?;
        out.extend(crate::seq_of(citing).zip(crate::seq_of(cited)));
    }

    Ok(out)
}

/// The heads the events of `writer` from `first` to `last` cite, each with
/// the seq of the event citing it, in seq order.
pub(crate) fn cited_heads(
    conn: &Connection,
    writer: WriterId,
    first: Seq,
    last: Seq,
) -> Result<Vec<(Seq, SeenHead)>, StoreError> {
    let mut statement = conn.prepare(CITED_HEADS)?;
    let args = params![writer.to_string(), crate::sql(first), crate::sql(last)];
    let rows = statement.query_map(args, |r| {
        Ok((r.get::<_, i64>(0)?, (r.get(1)?, r.get(2)?, r.get(3)?)))
    })?;

    let mut found = Vec::new();
    for row in rows {
        let (seq, cited) = row?;
        // Every number in the range is a seq, so none is passed over.
        let head = crate::seq_of(seq).map(|seq| {
            let head = seen_head(Address::new(writer, seq), cited)?;
            Ok::<_, StoreError>((seq, head))
        });
        found.extend(head.transpose()?);
    }

    Ok(found)
}

/// The head a row of `event_heads` says the event at `address` cites: its
/// writer, its seq and its hash.
pub(crate) fn seen_head(
    address: Address,
    (writer, seq, hash): (String, i64, String),
) -> Result<SeenHead, StoreError> {
    let corrupt = |what: &str| StoreError::Corrupt {
        address: Some(address),
        what: format!("cited head {what}"),
    };
    let writer = WriterId::parse(&writer).map_err(|_| corrupt("writer"))?;
    let seq = crate::seq_of(seq).ok_or_else(|| corrupt("seq"))?;
    let head = RecordDigest::from_text(&hash).map_err(|error| StoreError::Digest {
        address: Some(address),
        error: Box::new(error),
    })?;

    Ok(SeenHead::new(Address::new(writer, seq), head))
}

/// The seq of the last event of `writer`'s log; none for an empty log.
pub(crate) fn head(conn: &Connection, writer: WriterId) -> Result<Option<Seq>, StoreError> {
    const LAST: &str = "SELECT max(seq) FROM events WHERE writer = ?1";
    let last: Option<i64> = conn.query_row(LAST, [writer.to_string()], |r| r.get(0))?;

    Ok(last.and_then(|n| u64::try_from(n).ok()).and_then(Seq::new))
}

/// The `WHERE` clause and argument selecting the events `reach`
/// reaches, over `events e JOIN seats s`.
fn clause(reach: &RecallReach) -> (&'static str, String) {
    match reach {
        RecallReach::Writers(writers) => (
            "e.writer IN (SELECT value FROM json_each(?1))",
            Value::from(writers.iter().map(ToString::to_string).collect::<Vec<_>>()).to_string(),
        ),
        RecallReach::Rooms(rooms) => (
            "s.room IN (SELECT value FROM json_each(?1))",
            Value::from(rooms.iter().map(ToString::to_string).collect::<Vec<_>>()).to_string(),
        ),
    }
}

/// The counts of the events `reach` reaches. A compaction is a `system`
/// line of subtype `compact_boundary` the harness wrote, however its JSON
/// spells that: of the lines kept inline, each that spells the subtype out
/// or holds a `\u` escape is parsed. One in the payload store is read
/// whole, as its preview may end before either.
pub(crate) fn stats(store: &Store, reach: &RecallReach) -> Result<Stats, StoreError> {
    let (filter, argument) = clause(reach);
    let sql = format!(
        "SELECT count(*), coalesce(sum(e.kind = 'recall'), 0)
         FROM events e JOIN seats s ON s.writer = e.writer WHERE {filter}"
    );
    let both = |r: &rusqlite::Row<'_>| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?));
    let (events, recalls) = store.conn.query_row(&sql, [&argument], both)?;
    let mut statement = store.conn.prepare(&format!(
        "SELECT e.writer, e.seq, e.content, e.payload
         FROM events e JOIN seats s ON s.writer = e.writer
         WHERE {filter} AND e.provenance = 'harness_text'
             AND (e.payload IS NOT NULL OR instr(e.content, 'compact_boundary') > 0
                 OR instr(e.content, '\\u') > 0)"
    ))?;
    let rows = statement.query_map([&argument], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
    })?;
    let mut compactions = 0;
    for row in rows {
        let (writer, seq, inline, payload): (String, i64, _, Option<String>) = row?;
        let address = source::address(&writer, seq)?;
        let content = store.content(address, inline, payload.as_deref())?;
        compactions += u64::from(content.as_ref().is_some_and(is_compact_boundary));
    }

    Ok(Stats {
        events: u64::try_from(events).unwrap_or(0),
        recalls: u64::try_from(recalls).unwrap_or(0),
        compactions,
    })
}

/// Whether the content of a line is a `system` line of subtype
/// `compact_boundary`.
fn is_compact_boundary(content: &Value) -> bool {
    let line = content["text"]
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok());

    line.is_some_and(|l| l["type"] == "system" && l["subtype"] == "compact_boundary")
}

#[cfg(test)]
mod tests;
