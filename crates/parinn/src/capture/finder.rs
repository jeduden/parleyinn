//! What live ingest shares with the MCP server, and the finding of each
//! tool call's run through it (PRV-14).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mcp::tool_call::Looked;

use super::passes::Passes;

/// How often a call waiting for its tool-use id looks again.
const LOOK: Duration = Duration::from_millis(10);

/// What live ingest shares with the server: the runs of each tool-use
/// id its ingest read, its passes over the transcripts, whether it holds
/// a session binding, whether capture is off, and whether it should stop.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    pub(super) tool_uses: Mutex<BTreeMap<String, BTreeSet<String>>>,
    pub(super) passes: Passes,
    pub(super) serving: AtomicBool,
    pub(super) off: AtomicBool,
    stop: AtomicBool,
}

impl Shared {
    /// Tells live ingest to stop.
    pub(crate) fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    pub(super) fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    pub(super) fn runs_of(&self, tool_use_id: &str) -> Vec<String> {
        self.tool_uses
            .lock()
            .map(|t| t.get(tool_use_id).into_iter().flatten().cloned().collect())
            .unwrap_or_default()
    }

    pub(super) fn read(&self, tool_use_id: String, run: String) {
        if let Ok(mut t) = self.tool_uses.lock() {
            t.entry(tool_use_id).or_default().insert(run);
        }
    }
}

/// Finds each tool call's run through what live ingest read (PRV-14).
#[derive(Debug, Clone)]
pub(crate) struct Finder(pub(crate) Arc<Shared>);

/// A call waiting for a pass: the last one begun as it asked, and the last
/// one complete as it last looked for unread lines.
struct Waiting {
    asked: u64,
    looked: u64,
}

impl Finder {
    /// Whether ingest read a line carrying `tool_use_id`, and every line
    /// written by then, one of which may be another run's that carries it
    /// too (PRV-14). Where lines are left it asks once for a pass that reads
    /// them, and waits for that one alone: under runs that write all the
    /// time, a line is always left (I9). It looks at the transcripts again
    /// only once another pass is complete.
    fn told(&self, tool_use_id: &str, waiting: &mut Option<Waiting>) -> bool {
        if self.0.runs_of(tool_use_id).is_empty() {
            return false;
        }
        let passes = &self.0.passes;
        let complete = passes.complete_to();
        match waiting {
            Some(w) if complete > w.asked => return true,
            Some(w) if complete == w.looked => return false,
            _ => {}
        }
        if !passes.unread() {
            return true;
        }
        let asked = waiting.as_ref().map_or_else(|| passes.ask(), |w| w.asked);
        *waiting = Some(Waiting {
            asked,
            looked: complete,
        });

        false
    }
}

impl mcp::tool_call::Runs for Finder {
    /// Whether ingest reads the lines that name each call's run: not
    /// before it holds a session binding, nor while capture is off, when no
    /// call could find its run (ADM-02).
    fn serving(&self) -> bool {
        self.holds_session_binding() && !self.0.off.load(Ordering::SeqCst)
    }

    fn holds_session_binding(&self) -> bool {
        self.0.serving.load(Ordering::SeqCst)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "a call waits for ingest at most its bound in wall-clock time (PRV-14); \
                  no derived artifact reads it (I10)"
    )]
    fn find(&self, tool_use_id: &str, wait: Duration) -> Looked {
        let started = Instant::now();
        let mut waiting = None;
        loop {
            let told = self.told(tool_use_id, &mut waiting);
            let waited = started.elapsed();
            if told || waited >= wait {
                // Read after the passes were: what they read is in it.
                return Looked {
                    runs: self.0.runs_of(tool_use_id),
                    unread: !told,
                    waited,
                };
            }
            std::thread::sleep(LOOK);
        }
    }
}

#[cfg(test)]
mod tests;
