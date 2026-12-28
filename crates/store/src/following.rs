//! What goes with transcript lines in the transaction that appends them:
//! the refused copies of purged lines the ingest position crosses with
//! them (SEC-31), and what follows from them in the device seat, a prompt
//! match (PRV-08), a completion event (REC-28) or a repeat owner
//! (REC-04). An ingest never reads a recorded line again, so a line
//! without what follows from it would lose that for good.

use record::id::{Address, WriterId};
use rusqlite::{Transaction, params};
use serde_json::json;

use crate::source::Place;
use crate::{NewEvent, Out, StoreError};

/// What goes with the lines one transaction appends.
#[derive(Debug, Default, Clone, Copy)]
pub struct Along<'a> {
    /// The refused copies of purged lines the new position crosses.
    pub refused: &'a [Place],
    /// What follows from the lines, when anything does.
    pub follows: Option<&'a Follows>,
}

/// What follows from the lines one transaction appends.
#[derive(Debug, Clone)]
pub struct Follows {
    /// The writer of the device seat, whose log takes the events.
    pub writer: WriterId,
    pub events: Vec<Following>,
    /// The prompt commitments the lines use up, each a harness session
    /// and `prompt_id` (PRV-08).
    pub used: Vec<(String, String)>,
}

/// One event that follows from a line.
#[derive(Debug, Clone)]
pub struct Following {
    /// The line whose event's address the content is to name as `event`,
    /// by its index among the lines appended; none when it names no line.
    pub line: Option<usize>,
    pub event: NewEvent,
}

impl Follows {
    /// Appends the events, each naming its line's address of `lines`, and
    /// uses up the prompt commitments, in `tx`. The writer's segment
    /// stays open: the ingest closes it with those of its runs.
    pub(crate) fn append(
        &self,
        to: &Out<'_>,
        tx: &Transaction<'_>,
        lines: &[Address],
    ) -> Result<(), StoreError> {
        let events: Vec<NewEvent> = self
            .events
            .iter()
            .map(|following| {
                let mut event = following.event.clone();
                if let Some(address) = following.line.and_then(|i| lines.get(i)) {
                    event.content["event"] = json!(address.to_string());
                }
                event
            })
            .collect();
        if !events.is_empty() {
            to.append_chunk(tx, self.writer, &events, false)?;
        }
        for (session, prompt_id) in &self.used {
            tx.execute(
                "UPDATE prompt_commitments SET used = 1
                 WHERE harness_session = ?1 AND prompt_id = ?2",
                params![session, prompt_id],
            )?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests;
