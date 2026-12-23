//! What a hook handler settles in a store it opened, before it holds
//! its own.

use std::time::Duration;

use administration::refused_segment;
use hook::Hook;
use key::random::OsEntropy;
use store::Store;

use super::{Recording, count_untaken, held_beside};

impl Recording<'_> {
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
}
