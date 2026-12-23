//! The deferred merge (REC-25): closed segments of one writer become one,
//! so a writer keeps far fewer than 48 stored segments a day. It runs
//! outside every hook budget and rewrites the segments' table alone: no
//! address, commitment or chain head changes.

use record::id::{Seq, WriterId};
use rusqlite::{TransactionBehavior, params};

use crate::segment::{self, Segment};
use crate::{Store, StoreError, sql};

/// The closed segments of every writer that holds none of another format
/// version: `?2` is this parinn's version.
const MERGEABLE: &str = "WHERE closed = 1 AND ?1 = ?1 AND writer NOT IN
    (SELECT writer FROM segments WHERE format_version != ?2)";

/// Adjacent closed segments of `writer` that become one, from `first` to
/// `last`.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    writer: WriterId,
    first: Seq,
    last: Seq,
    /// How many segments it holds.
    segments: usize,
}

/// The runs of adjacent segments in `closed`, which is ordered by writer
/// then first seq.
fn runs(closed: Vec<Segment>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for s in closed {
        match runs.last_mut() {
            Some(run) if run.writer == s.writer && run.last.get() + 1 == s.first.get() => {
                run.last = s.last;
                run.segments += 1;
            }
            _ => runs.push(Run {
                writer: s.writer,
                first: s.first,
                last: s.last,
                segments: 1,
            }),
        }
    }

    runs
}

impl Store {
    /// Merges each run of adjacent closed segments of one writer into
    /// one, in one transaction, and returns how many segments that
    /// removed. A writer holding a segment of another format version
    /// than this parinn's is left as it is (ADM-05).
    ///
    /// # Errors
    ///
    /// Fails, changing nothing, when SQLite does or a row does not parse.
    pub fn merge_closed_segments(&mut self) -> Result<usize, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let closed: Vec<Segment> = segment::select(&tx, MERGEABLE, "")?
            .into_iter()
            .collect::<Result<_, _>>()
            .map_err(|bad| StoreError::Corrupt {
                address: None,
                what: bad.0,
            })?;
        let mut removed = 0;
        for run in runs(closed).into_iter().filter(|r| r.segments > 1) {
            let writer = run.writer.to_string();
            tx.execute(
                "DELETE FROM segments WHERE writer = ?1 AND first_seq > ?2 AND first_seq <= ?3",
                params![writer, sql(run.first), sql(run.last)],
            )?;
            tx.execute(
                "UPDATE segments SET last_seq = ?3 WHERE writer = ?1 AND first_seq = ?2",
                params![writer, sql(run.first), sql(run.last)],
            )?;
            removed += run.segments - 1;
        }
        tx.commit()?;

        Ok(removed)
    }
}

#[cfg(test)]
mod tests;
