//! The prompt commitments a purge erases (SEC-31, PRV-08): each whose
//! `prompt_id` a purged event carries, matched or not, and each its
//! caller names as recorded inside the purge's scope or time window.
//! With its key a prompt commitment confirms a guess at the prompt, so
//! both go; the row stays, so a line carrying the `prompt_id` later is
//! told from one no hook saw.

use std::collections::BTreeSet;

use record::event::EventKind;
use rusqlite::{Connection, Rows, params};
use serde_json::Value;

use super::ends::Ends;
use super::{Erase, Unread, names, text_of};
use crate::{Store, StoreError, sql};

/// A prompt commitment by what names it: its harness session and
/// `prompt_id`.
pub type PromptCommitmentName = (String, String);

/// A prompt commitment whose key the store still holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldPromptCommitment {
    pub name: PromptCommitmentName,
    /// When its hook ran, in seconds since the Unix epoch.
    pub at: Option<u64>,
}

const HELD: &str = "SELECT c.harness_session, c.prompt_id, o.at
    FROM prompt_commitments c LEFT JOIN
        (SELECT harness_session, prompt_id, min(at) AS at FROM hook_observations
         WHERE prompt_id IS NOT NULL GROUP BY harness_session, prompt_id) o
        ON o.harness_session = c.harness_session AND o.prompt_id = c.prompt_id
    WHERE c.commitment_key <> '' ORDER BY c.harness_session, c.prompt_id";

/// The contents of a range that may carry a `prompt_id`: in the event's
/// own field, or as `promptId` in the transcript line it records.
const CARRYING: &str = "SELECT content, payload, rowid, writer, seq FROM events
    WHERE writer = ?1 AND seq BETWEEN ?2 AND ?3 AND (payload IS NOT NULL
        OR instr(content, 'prompt_id') > 0 OR instr(content, 'promptId') > 0)";

const MATCHES: &str = "SELECT content, payload, rowid, writer, seq FROM events
    WHERE kind = ?1 AND (content IS NOT NULL OR payload IS NOT NULL)";

/// Erases the key and commitment of the held rows a condition picks.
const FORGET: &str = "UPDATE prompt_commitments SET commitment_key = '', commitment = ''
    WHERE commitment_key <> '' AND prompt_id = ?1";

impl Store {
    /// The prompt commitments the store holds the key of, by harness
    /// session and `prompt_id`.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn held_prompt_commitments(&self) -> Result<Vec<HeldPromptCommitment>, StoreError> {
        let mut statement = self.conn.prepare(HELD)?;
        let rows = statement.query_map([], |r| {
            Ok(HeldPromptCommitment {
                name: (r.get(0)?, r.get(1)?),
                at: r
                    .get::<_, Option<i64>>(2)?
                    .and_then(|at| u64::try_from(at).ok()),
            })
        })?;

        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The `prompt_id`s the events of `ranges` carry, those a prompt
    /// match recorded for one of them among these, which are known when
    /// the event cannot be read; and the events that could not be read,
    /// which are purged all the same (I6).
    pub(super) fn carried_prompt_ids(
        &self,
        ranges: &[Erase],
    ) -> Result<(BTreeSet<String>, Unread), StoreError> {
        let mut ids = BTreeSet::new();
        let mut unread = Unread::new();
        let mut statement = self.conn.prepare(CARRYING)?;
        for range in ranges {
            let bound = params![range.writer.to_string(), sql(range.first), sql(range.last)];
            self.contents_of(statement.query(bound)?, &mut unread, &mut |content| {
                ids.extend(carried(content));
            })?;
        }
        let mut statement = self.conn.prepare(MATCHES)?;
        let rows = statement.query([EventKind::PromptMatch.as_str()])?;
        self.contents_of(rows, &mut unread, &mut |content| {
            if ranges.iter().any(|range| names(&content["event"], range)) {
                ids.extend(content["prompt_id"].as_str().map(str::to_owned));
            }
        })?;

        Ok((ids, unread))
    }

    /// Hands `visit` the content of each of `rows`, which read
    /// `content`, `payload`, the row number, `writer` and `seq`; one that
    /// cannot be read, or that lies in a segment of an unsupported format
    /// version (REC-21), joins `unread`.
    fn contents_of(
        &self,
        mut rows: Rows<'_>,
        unread: &mut Unread,
        visit: &mut dyn FnMut(&Value),
    ) -> Result<(), StoreError> {
        let mut ends = Ends::default();
        while let Some(row) = rows.next()? {
            let read = ends
                .supported(&self.conn, row.get(3), row.get(4))?
                .and_then(|_| text_of(&self.payloads, row.get(0), row.get(1)))
                .and_then(|text| serde_json::from_str::<Value>(&text).ok());
            match read {
                Some(content) => visit(&content),
                None => {
                    unread.insert(row.get(2)?);
                }
            }
        }

        Ok(())
    }
}

/// The `prompt_id`s an event's `content` carries.
fn carried(content: &Value) -> impl Iterator<Item = String> {
    let line: Value = content["text"]
        .as_str()
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default();

    [&content["prompt_id"], &line["promptId"]]
        .map(|id| id.as_str().map(str::to_owned))
        .into_iter()
        .flatten()
}

/// Erases the key and commitment of each prompt commitment whose
/// `prompt_id` is in `carried`, in any harness session, and of each in
/// `named`; returns how many held one.
pub(super) fn forget(
    conn: &Connection,
    carried: &BTreeSet<String>,
    named: &[PromptCommitmentName],
) -> Result<u64, StoreError> {
    let mut of_id = conn.prepare(FORGET)?;
    let mut count = 0;
    for id in carried {
        count += of_id.execute([id])?;
    }
    let mut of_name = conn.prepare(&format!("{FORGET} AND harness_session = ?2"))?;
    for (session, id) in named {
        count += of_name.execute([id, session])?;
    }

    Ok(count as u64)
}

#[cfg(test)]
mod tests;
