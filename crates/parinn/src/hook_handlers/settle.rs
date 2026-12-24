//! What a hook handler reads and settles in a store it opened, before it
//! holds its own, and what it says of one that did not open.

use std::time::Duration;

use administration::act::Recorded;
use administration::refused_segment;
use hook::Hook;
use key::random::OsEntropy;
use store::{Store, StoreError};

use super::{Recording, count_untaken, held_beside};
use crate::{refused_store, settings};

impl Recording<'_> {
    /// The principal acts `store` holds, which decide the settings in
    /// force; none while they turn capture off, so that this handler holds
    /// and audits nothing of its hook input (ADM-02). Before there is a
    /// store no act turned it off. When they cannot be read while capture
    /// is on, the handler goes on without the accepted configuration (I9),
    /// which is audited and counted (I6). So is that whether capture is on
    /// does not read: the handler may not take it as on, so it holds
    /// nothing then either.
    pub(super) fn acts_while_capturing(&self, store: Option<&Store>) -> Option<Vec<Recorded>> {
        let Some(store) = store else {
            return Some(Vec::new());
        };
        let read = settings::acts_in(self.home, store);
        match settings::capture_is_on_by(&read, self.home, store) {
            Ok(true) => {}
            Ok(false) => return None,
            Err(error) => {
                self.audit(&settings::capture_unread(self.job.hook.operation()));
                // After the audit entry, which must not wait on the log.
                tracing::warn!(%error, "read whether capture is on");
                return None;
            }
        }

        Some(read.unwrap_or_else(|error| {
            self.failed("acts not read");
            // After the audit entry, which must not wait on the log.
            tracing::warn!(%error, "read the principal acts");
            Vec::new()
        }))
    }

    /// What an opened `store` is owed before this handler holds its own:
    /// held entries past their expiry are taken, untaken ones counted,
    /// and each refused segment recorded in the device seat (REC-21). A
    /// refusal that cannot be recorded is counted (I6).
    pub(super) fn settle(&self, store: &mut Store) {
        let expired = self.intake_expiry();
        held_beside::take_until(self.home, store, &|o| self.audit(o), &expired);
        // A `SessionStart` or `SessionEnd` handler waits for no other
        // process here: its wait is left for holding its observation.
        if matches!(self.job.hook, Hook::SessionStart | Hook::SessionEnd) {
            // Unset, the handler is stopped at its hook budget.
            let _ = store.wait_at_most(Duration::ZERO);
        }
        count_untaken(store, self.job.now, &|o| self.audit(o));
        if refused_segment::record_in(self.home, store, &mut OsEntropy).is_err() {
            self.failed("a segment refusal could not be recorded");
        }
    }

    /// The handler's failure to open the store, as `e` says. A refused
    /// store is audited and counted as one too (ADM-05).
    pub(super) fn unopened(&self, e: &StoreError) -> &'static str {
        if refused_store::is_refusal(e) {
            self.audit(&refused_store::occurrence(self.job.hook.operation()));
        }

        "store could not be opened"
    }
}
