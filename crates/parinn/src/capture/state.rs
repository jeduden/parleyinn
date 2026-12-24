//! Whether capture is on, as a running MCP server reads it before each
//! round of live ingest (ADM-02): from the acts in this node's device
//! seat, so a server that already runs as `parinn uninstall` turns capture
//! off stops too.

use administration::AdminError;
use administration::act::capture_is_on_in;
use record::id::{Seq, WriterId};
use store::Store;

/// What a running MCP server last read of whether capture is on.
#[derive(Debug, Default)]
pub(super) struct CaptureState {
    /// The last event the device seat's log held then: a round comes every
    /// 100 ms, so the acts are read again only once that log grew.
    read_to: Option<Seq>,
    off: bool,
}

impl CaptureState {
    /// Whether capture is off by the acts in `device`'s writer. What was
    /// read last stands while `store` does not open or read, so that no
    /// failure turns capture on or off.
    pub(super) fn is_off(&mut self, store: Option<&Store>, device: WriterId) -> bool {
        if let Some(Ok(read)) = store.map(|store| self.read(store, device)) {
            *self = read;
        }

        self.off
    }

    /// The state by `store`. Its log's end is read before its acts: an act
    /// taken between the two is read again next time, never missed.
    fn read(&self, store: &Store, device: WriterId) -> Result<Self, AdminError> {
        let read_to = store.head(device)?;
        let off = if read_to == self.read_to {
            self.off
        } else {
            !capture_is_on_in(store, device)?
        };

        Ok(Self { read_to, off })
    }
}

#[cfg(test)]
mod tests;
