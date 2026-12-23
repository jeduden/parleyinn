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

/// What live ingest keeps between reads to record run ends, so a read
/// costs what it gained (NFR-01, NFR-05): what it learned of the record,
/// and the store and node it records through.
pub(super) struct RunEnds {
    tracker: Tracker,
    open: Option<(Store, Node)>,
    /// Whether a read gained lines since run ends were last recorded;
    /// every transcript is read first, as a subagent's is after its
    /// parent's line that reports it.
    pub(super) due: bool,
    /// How long a failed record waits before it is tried again, so a
    /// failure that lasts costs one try and one audit entry each time,
    /// not one a poll (I9).
    pub(super) retry_after: Duration,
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
            retry_at: None,
        }
    }
}

impl RunEnds {
    /// Whether run ends are to be recorded now.
    pub(super) fn ready(&self) -> bool {
        self.due && self.retry_at.is_none_or(|at| now_instant() >= at)
    }
}

impl Running {
    /// Records each run end the bound harness sessions' runs call for
    /// (LMK-01). A failure is audited and tried again after a wait,
    /// whether or not a read gains anything meanwhile.
    pub(super) fn record_run_ends(&mut self) {
        let harness_sessions: BTreeSet<String> = self
            .sessions
            .iter()
            .map(|b| Defaults::of(&b.main).own().harness_session)
            .collect();
        self.ends.due = false;
        self.ends.retry_at = None;
        let recorded = self.try_run_ends(&harness_sessions);
        for _ in 0..self.ends.tracker.take_unread() {
            self.audit(&Occurrence::Degraded {
                kind: Kind::Dropped,
                counter: Counter::RunEndUnread,
                operation: "mcp",
                detail: "a recorded run end does not read and closes no span",
            });
        }
        if let Err(e) = recorded {
            self.ends.due = true;
            self.ends.retry_at = now_instant().checked_add(self.ends.retry_after);
            // Debug keeps the typed error and its causes (ENG-04).
            tracing::warn!(error = ?e, "record run ends");
            self.audit(&Occurrence::Degraded {
                kind: Kind::Failed,
                counter: Counter::LiveIngestFailed,
                operation: "mcp",
                detail: "a run end could not be recorded; it is tried again later",
            });
        }
    }

    /// Records them through the store and node an earlier read opened, or
    /// opens them; both are dropped after a failure, to be opened again.
    fn try_run_ends(&mut self, harness_sessions: &BTreeSet<String>) -> Result<usize, IngestError> {
        let (mut store, node) = match self.ends.open.take() {
            Some(open) => open,
            None => {
                let home = &self.capture.home;
                let store = Store::open(&home.store())?;
                let node = Node::find(home, &store).map_err(IngestError::Admin)?;
                (store, node)
            }
        };
        let recorded =
            self.ends
                .tracker
                .record(&mut store, &node, harness_sessions, &mut OsEntropy)?;
        self.ends.open = Some((store, node));

        Ok(recorded)
    }
}
