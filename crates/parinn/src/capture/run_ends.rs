//! Live ingest's record of run ends (LMK-01).

use std::collections::BTreeSet;

use administration::node::Node;
use audit::entry::{Counter, Kind, Occurrence};
use ingest::IngestError;
use ingest::run::Defaults;
use ingest::run_end::Tracker;
use key::random::OsEntropy;
use store::Store;

use super::Running;

/// What live ingest keeps between reads to record run ends, so a read
/// costs what it gained (NFR-01, NFR-05): what it learned of the record,
/// and the store and node it records through.
#[derive(Default)]
pub(super) struct RunEnds {
    tracker: Tracker,
    open: Option<(Store, Node)>,
    /// Whether a read gained lines since run ends were last recorded;
    /// every transcript is read first, as a subagent's is after its
    /// parent's line that reports it.
    pub(super) due: bool,
}

impl Running {
    /// Records each run end the bound harness sessions' runs call for
    /// (LMK-01). A failure is audited, and the next read that gains
    /// anything tries again.
    pub(super) fn record_run_ends(&mut self) {
        let harness_sessions: BTreeSet<String> = self
            .sessions
            .iter()
            .map(|b| Defaults::of(&b.main).own().harness_session)
            .collect();
        self.ends.due = false;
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
            // Debug keeps the typed error and its causes (ENG-04).
            tracing::warn!(error = ?e, "record run ends");
            self.audit(&Occurrence::Degraded {
                kind: Kind::Failed,
                counter: Counter::LiveIngestFailed,
                operation: "mcp",
                detail: "a run end could not be recorded; the next read tries again",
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
