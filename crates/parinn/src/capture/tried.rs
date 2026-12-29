//! When something that failed is tried again: a second later. So each try
//! that fails has its own audit entry and its own count (OPS-01), and they
//! are few enough to bury no other failure (I6).

/// The second in which something last failed, if it did.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Tried(Option<u64>);

impl Tried {
    /// Whether to try it at `now`: not in the second in which it failed.
    pub(super) fn is_due(self, now: u64) -> bool {
        self.0 != Some(now)
    }

    /// Notes that it failed at `now`.
    pub(super) fn failed(&mut self, now: u64) {
        self.0 = Some(now);
    }
}

#[cfg(test)]
mod tests;
