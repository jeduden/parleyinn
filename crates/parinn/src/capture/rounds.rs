//! The rounds of live ingest: each reads whether capture is on and takes
//! the session bindings held since the last, before the transcripts are
//! read (ADM-02, REC-13).

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use administration::AdminError;
use administration::node::Node;
use audit::entry::{Counter, Kind, Occurrence};
use store::{Held, Store, StoreError};

use super::state::LastRead;
use super::{Bound, Running};
use crate::repository_identity;
use crate::settings::capture_unread;

impl Running {
    /// One round of live ingest: takes the session bindings held since
    /// the last and reads what each transcript gained; nothing while
    /// capture is off (ADM-02).
    pub(super) fn look(&mut self) {
        if self.bind() {
            self.poll();
        }
    }

    /// Takes the session bindings held since the last round, unless capture
    /// is off (ADM-02). Whether it is on, so that the transcripts are read
    /// and run ends recorded. A server below no harness process takes no
    /// session binding, so it has no run whose capture could be off.
    pub(super) fn bind(&mut self) -> bool {
        let Some(harness) = self.capture.harness else {
            return true;
        };
        let (store, read) = self.read_state();
        if self.stands_down(read) {
            return false;
        }
        if let Some(mut store) = store {
            self.take_bindings(&mut store, harness);
        }

        true
    }

    /// Whether capture is on as the store now says, and that store: a round
    /// opens it once, for this and for the session bindings it takes, whose
    /// repository bind keeps to the payload threshold (REC-09).
    fn read_state(&self) -> (Option<Store>, Result<LastRead, AdminError>) {
        let threshold = self.capture.inputs.payload.payload_threshold;
        match Store::open(&self.capture.home.store()) {
            Ok(store) => {
                let read = self.state.read(&self.capture.home, &store);
                (Some(store.with_payload_threshold(threshold)), read)
            }
            Err(e) => (None, Err(e.into())),
        }
    }

    /// Whether capture is off, by what the round `read`. Where it could not
    /// read, that is audited, counted and logged (I6), and what was read
    /// last stands. As capture turns off the server closes its run seats'
    /// open segments, which it stops appending to (REC-19). It keeps its
    /// transcripts and its start marker, so it resumes at each ingest
    /// position once capture is on again, and one that stops before then
    /// audits what it left (REC-13).
    fn stands_down(&mut self, read: Result<LastRead, AdminError>) -> bool {
        if let Some(error) = self.state.keep(read) {
            self.audit(&capture_unread("mcp"));
            // After the audit entry, which must not wait on the log.
            tracing::warn!(%error, "read whether capture is on");
        }
        let off = self.state.is_off();
        let was_off = self.capture.shared.off.swap(off, Ordering::SeqCst);
        if off && !was_off && !self.seats.runs().is_empty() {
            self.close_segments();
        }

        off
    }

    /// Takes every session binding `store` holds of `harness`, its harness
    /// process, that no MCP server took, each transcript path resolved
    /// within the transcript roots or the run's worktree. Where the store
    /// gives none up, the next round tries again: that is audited, counted
    /// and logged once until a round takes them (I6), and one that stays
    /// untaken is counted too (REC-19).
    fn take_bindings(&mut self, store: &mut Store, harness: u32) {
        let taken = match store.take_bindings(harness) {
            Ok(taken) => taken,
            Err(error) => return self.bindings_not_taken(&error),
        };
        self.untaken = false;
        self.bind_repositories(store, &taken);
        for held in taken {
            // The run's worktree, from the cwd of the session binding it
            // holds, is an allowed root for reading (SEC-18).
            let cwd = Path::new(&held.observation.cwd);
            self.capture.roots = self.capture.roots.clone().with_worktree(cwd);
            let path = PathBuf::from(&held.observation.transcript_path);
            if let Some(main) = self.resolve(&path) {
                self.sessions.push(Bound { main });
                // Unread from now on, before a call can be served (PRV-14).
                self.serve_sessions();
            }
            self.capture.shared.serving.store(true, Ordering::SeqCst);
        }
    }

    /// Audits, once until a round takes them, that the session bindings
    /// could not be taken: a round comes every 100 ms.
    fn bindings_not_taken(&mut self, error: &StoreError) {
        if std::mem::replace(&mut self.untaken, true) {
            return;
        }
        self.audit(&Occurrence::Degraded {
            kind: Kind::Failed,
            counter: Counter::LiveIngestFailed,
            operation: "mcp",
            detail: "the session bindings could not be taken; the next round tries again",
        });
        // After the audit entry, which must not wait on the log.
        tracing::warn!(%error, "take the session bindings");
    }

    /// Binds the identity of the repositories the session bindings just
    /// taken showed, a hook event that fired after this server started
    /// included (LANE-02). An MCP server starts its node before its live
    /// ingest; where it no longer reads, none is bound, which is audited and
    /// counted (I6). The next MCP server to start binds them: its
    /// [`bind_observed`](repository_identity::bind_observed) looks at each
    /// session binding already taken that no look has marked.
    fn bind_repositories(&self, store: &mut Store, taken: &[Held]) {
        if taken.is_empty() {
            return;
        }
        let node = match Node::find(&self.capture.home, store) {
            Ok(node) => node,
            Err(error) => {
                self.audit(&Occurrence::Degraded {
                    kind: Kind::Failed,
                    counter: Counter::RepositoryBindFailed,
                    operation: "repository bind",
                    detail: "the node could not be read: the next MCP server to start looks at the clone again",
                });
                // After the audit entry, which must not wait on the log.
                tracing::warn!(%error, "bind the repositories of new session bindings");
                return;
            }
        };
        let say = |occurrence: &Occurrence| {
            self.audited(occurrence);
        };
        repository_identity::bind_held(
            &say,
            self.capture.ceiling.as_deref(),
            store,
            &node,
            taken.to_vec(),
            &repository_identity::start_deadline(),
        );
    }
}
