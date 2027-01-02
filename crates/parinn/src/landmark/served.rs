//! What `landmark_list` reads landmarks with (LMK-02): the spans of the
//! runs in scope, derived from the record on every call, so a purge or a
//! quarantine holds from the next one on (I5). Each landmark is read only
//! once the call comes to it, newest first, so a call reads no more than
//! it returns.

use std::collections::BTreeSet;
use std::time::Duration;

use administration::origin::DeviceKeys;
use administration::quarantine::Quarantine;
use ingest::IngestError;
use ingest::landmark::{self, Landmark, Shown};
use key::signing::PublicKey;
use mcp::landmark_list::{ClosedSpan, Landmarks, LandmarksError, Names, StructuralHeadline};
use record::id::{Address, WriterId};
use store::Store;

use crate::repository_identity::deadline;

/// How long one call may read (ENG-03).
const WITHIN: Duration = Duration::from_secs(2);

/// Reads the landmarks of the node whose device key is `device_key`.
pub(crate) struct Reader {
    pub(crate) device_key: PublicKey,
}

impl Reader {
    fn read_until(
        &self,
        (store, writers): (&Store, &BTreeSet<WriterId>),
        from: Option<Address>,
        quarantine: &Quarantine<'_>,
        take: &mut dyn FnMut(ClosedSpan) -> bool,
        passed: &dyn Fn() -> bool,
    ) -> Result<(), LandmarksError> {
        let keys = DeviceKeys::load(store, &self.device_key).map_err(IngestError::Store);
        let keys = keys.map_err(not_read)?;
        let spans = landmark::closed_spans(store, &keys, writers, passed).map_err(not_read)?;
        let first = match from {
            Some(from) => landmark::holding(&spans, from).ok_or(LandmarksError::NoSuchSpan)?,
            None => 0,
        };
        for (span, turn) in &spans[first..] {
            let read = landmark::read(store, span, quarantine, passed).map_err(not_read)?;
            let closed = ClosedSpan {
                writer: span.writer,
                from: span.from,
                to: span.to,
                headline: headline(&read, *turn),
            };
            if !take(closed) {
                break;
            }
        }

        Ok(())
    }
}

impl Landmarks for Reader {
    fn read(
        &self,
        store: &Store,
        writers: &BTreeSet<WriterId>,
        from: Option<Address>,
        quarantine: &Quarantine<'_>,
        take: &mut dyn FnMut(ClosedSpan) -> bool,
    ) -> Result<(), LandmarksError> {
        self.read_until((store, writers), from, quarantine, take, &deadline(WITHIN))
    }
}

fn not_read(e: IngestError) -> LandmarksError {
    match e {
        IngestError::DeadlinePassed => LandmarksError::TimedOut,
        e => LandmarksError::Unread(e.to_string()),
    }
}

/// What the landmark `read` of a span in the turn `turn` says, as
/// `landmark_list` and `parinn landmark list` show it.
pub(super) fn headline(read: &Landmark, turn: Option<u64>) -> StructuralHeadline {
    let names = |shown: Shown| Names {
        shown: shown.names,
        left_out: shown.left_out,
    };

    StructuralHeadline {
        turns: turn.map(|turn| (turn, turn)),
        events: read.events().collect(),
        tools: names(read.tools()),
        files: names(read.files()),
        errors: read.errors,
    }
}

#[cfg(test)]
mod tests;
