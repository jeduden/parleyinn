//! Whether capture is on, as a running MCP server reads it before each
//! round of live ingest (ADM-02): from the acts in this node's device
//! seat, so a server that already runs as `parinn uninstall` turns capture
//! off stops too.

use administration::AdminError;
use administration::act::capture_is_on_in;
use record::id::{Seq, WriterId};
use store::{Store, StoreError};

/// What a running MCP server last read of whether capture is on.
#[derive(Debug, Default)]
pub(super) struct CaptureState {
    /// None until a round could read it.
    last: Option<LastRead>,
    /// Whether the last round could not, which is told once until one can.
    unread: bool,
}

/// What a round read.
#[derive(Debug, Clone, Copy)]
struct LastRead {
    /// The last event the device seat's log held then: a round comes every
    /// 100 ms, so the acts are read again only once that log grew.
    to: Option<Seq>,
    off: bool,
}

impl CaptureState {
    /// Whether capture is off, as it was last read. Until it is read a
    /// first time it counts as off: `parinn uninstall` may have turned it
    /// off before the server started.
    pub(super) fn is_off(&self) -> bool {
        self.last.is_none_or(|last| last.off)
    }

    /// Reads whether capture is on again, by the acts in `device`'s writer.
    /// Where `store` does not open or read, what was read last stands, so
    /// that no failure turns capture on or off, and this gives why, once
    /// until a round can read it (I6).
    pub(super) fn read_again(
        &mut self,
        store: Result<&Store, &StoreError>,
        device: WriterId,
    ) -> Option<String> {
        let read = store
            .map_err(ToString::to_string)
            .and_then(|store| self.read(store, device).map_err(|e| e.to_string()));
        let told = std::mem::replace(&mut self.unread, read.is_err());

        match read {
            Ok(read) => {
                self.last = Some(read);
                None
            }
            Err(why) => (!told).then_some(why),
        }
    }

    /// The state by `store`. Its log's end is read before its acts: an act
    /// taken between the two is read again next time, never missed.
    fn read(&self, store: &Store, device: WriterId) -> Result<LastRead, AdminError> {
        let to = store.head(device)?;
        if let Some(last) = self.last.filter(|last| last.to == to) {
            return Ok(last);
        }

        Ok(LastRead {
            to,
            off: !capture_is_on_in(store, device)?,
        })
    }
}

#[cfg(test)]
mod tests;
