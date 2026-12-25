//! Live ingest's record of run ends (LMK-01).

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use administration::node::Node;
use audit::entry::{Counter, Kind, Occurrence};
use ingest::IngestError;
use ingest::run::Defaults;
use ingest::run_end::Tracker;
use key::random::OsEntropy;
use store::Store;

use super::{Running, SEGMENT_EVERY, now_instant};

/// What the audit entry of a failed record says while live ingest reads
/// on.
pub(super) const TRIED_AGAIN: &str = "a run end could not be recorded; it is tried again later";

/// What it says once the server stops, when nothing tries again.
pub(super) const AT_STOP: &str = "a run end could not be recorded before the MCP server stopped";

/// How long the MCP server's start may read its transcripts before it
/// answers its first call (ENG-03, I9), well within the 30 s Claude Code
/// waits for a server by default. The first poll reads on from there.
pub(super) const START_WITHIN: Duration = Duration::from_secs(5);

/// How long one look for run ends may take while live ingest polls
/// (ENG-03): the transcripts are read again only after it, and the next
/// look goes on from what this one read.
pub(super) const LOOK_WITHIN: Duration = Duration::from_secs(1);

/// How long a stopping server goes on reading its transcripts and looking
/// for run ends (ENG-03). Looks read about a hundred thousand events of
/// the record a second, and the polls read most of a harness session's
/// before. When it passes, the run ends not yet recorded are left out,
/// which is audited, and their runs' last spans stay open unless a later
/// server of the harness session finds them; the lines not yet read are
/// left to the next ingest, as any remainder is. The rest of the stop must
/// still fit in the time `parinn mcp` waits for it.
pub(super) const STOP_WITHIN: Duration = Duration::from_secs(3);

// A poll's look and the stop after it end before the MCP server exits.
const _: () =
    assert!(LOOK_WITHIN.as_nanos() + STOP_WITHIN.as_nanos() < crate::CAPTURE_STOP.as_nanos());

/// Starts a deadline that long from now: whether it has passed.
pub(super) type Deadlines = Box<dyn Fn(Duration) -> Box<dyn Fn() -> bool> + Send>;

/// What live ingest keeps between reads to record run ends, so a read
/// costs what it gained, not what the record holds: what it learned of
/// the record, and the store and node it records through.
pub(super) struct RunEnds {
    tracker: Tracker,
    open: Option<(Store, Node)>,
    /// Whether the next pass is to look for run ends: a read gained
    /// something since the last look, a run end that look found waits, or
    /// it failed.
    pub(super) due: bool,
    /// How long a failed record waits before it is tried again, so a
    /// failure that lasts costs one try and one audit entry each time,
    /// not one a poll (I9).
    pub(super) retry_after: Duration,
    /// What starts the deadlines; a test passes its own.
    pub(super) deadline: Deadlines,
    /// Not before when a failed record is tried again.
    retry_at: Option<Instant>,
}

impl Default for RunEnds {
    fn default() -> Self {
        Self {
            tracker: Tracker::default(),
            open: None,
            due: false,
            retry_after: SEGMENT_EVERY,
            deadline: Box::new(|within| Box::new(crate::repository_identity::deadline(within))),
            retry_at: None,
        }
    }
}

impl RunEnds {
    /// Whether run ends are to be looked for now.
    pub(super) fn ready(&self) -> bool {
        self.due && self.retry_at.is_none_or(|at| now_instant() >= at)
    }
}

impl Running {
    /// Looks for the run ends that the bound harness sessions' runs call
    /// for, and records those the last look found too (LMK-01). While one
    /// waits, the next pass looks again, whether or not a read gains
    /// anything. A failure, as is a deadline that has `passed`, is audited,
    /// `failed` saying what comes of it, and puts the next look off for a
    /// while.
    pub(super) fn record_run_ends(&mut self, failed: &'static str, passed: &dyn Fn() -> bool) {
        let harness_sessions: BTreeSet<String> = self
            .sessions
            .iter()
            .map(|b| Defaults::of(&b.main).own().harness_session)
            .collect();
        self.ends.retry_at = None;
        let looked = self.try_run_ends(&harness_sessions, passed);
        for _ in 0..self.ends.tracker.take_unread() {
            self.audit(&Occurrence::Degraded {
                kind: Kind::Dropped,
                counter: Counter::RunEndUnread,
                operation: "mcp",
                detail: "a recorded run end does not read and closes no span",
            });
        }
        match looked {
            Ok(waits) => self.ends.due = waits,
            Err(e) => {
                self.ends.due = true;
                self.ends.retry_at = now_instant().checked_add(self.ends.retry_after);
                // Debug keeps the typed error and its causes (ENG-04).
                tracing::warn!(error = ?e, "record run ends");
                self.audit(&Occurrence::Degraded {
                    kind: Kind::Failed,
                    counter: Counter::LiveIngestFailed,
                    operation: "mcp",
                    detail: failed,
                });
            }
        }
    }

    /// Looks through the store and node an earlier look opened, or opens
    /// them; both are dropped after a failure, to be opened again.
    /// Whether a run end waits.
    fn try_run_ends(
        &mut self,
        harness_sessions: &BTreeSet<String>,
        passed: &dyn Fn() -> bool,
    ) -> Result<bool, IngestError> {
        let (mut store, node) = match self.ends.open.take() {
            Some(open) => open,
            None => {
                let home = &self.capture.home;
                let store = Store::open(&home.store())?;
                let node = Node::find(home, &store).map_err(IngestError::Admin)?;
                (store, node)
            }
        };
        let waits = self.ends.tracker.record(
            &mut store,
            &node,
            harness_sessions,
            &mut OsEntropy,
            passed,
        )?;
        self.ends.open = Some((store, node));

        Ok(waits)
    }
}
