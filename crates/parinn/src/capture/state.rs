//! Whether capture is on, as a running MCP server reads it before each
//! round of live ingest (ADM-02): from the acts in this node's device
//! seat, so a server that already runs as `parinn uninstall` turns capture
//! off stops too.

use administration::AdminError;
use administration::act::capture_is_on_in;
use administration::home::Home;
use administration::node::Node;
use record::id::{Seq, WriterId};
use store::Store;

use crate::settings::on_by_every_device_seat;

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
pub(super) struct LastRead {
    /// The writer of the device seat whose acts it read.
    device: WriterId,
    /// How many seats the store held then: a node identity change adds a
    /// device seat (REC-24), so the node is looked for again only once that
    /// number changed. None while a start was not finished, whose device
    /// key may not be in place yet.
    seats: Option<i64>,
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

    /// What a round reads in `store`, by the acts in the current device
    /// seat of `home`'s node, whose writer was `started_with` when the
    /// server started. That log's end is read before its acts: an act taken
    /// between the two is read again next time, never missed.
    ///
    /// # Errors
    ///
    /// Fails when the seats, the log or an act the state needs does not
    /// read.
    pub(super) fn read(
        &self,
        home: &Home,
        store: &Store,
        started_with: WriterId,
    ) -> Result<LastRead, AdminError> {
        let (found, seats) = self.device(home, store)?;
        let known = self.last.map_or(started_with, |last| last.device);
        let device = found.unwrap_or(known);
        let to = store.head(device)?;
        let same = |last: &LastRead| last.device == device && last.to == to;
        let off = match self.last.filter(same) {
            _ if found.is_none() => !on_by_every_device_seat(store)?,
            Some(last) => last.off,
            None => !capture_is_on_in(store, device)?,
        };

        Ok(LastRead {
            device,
            seats,
            to,
            off,
        })
    }

    /// The current device seat's writer, and the number of seats it holds
    /// for. No writer where the node is not found, as once its device key is
    /// gone: a seat added since may be its last device seat, so any device
    /// seat then keeps capture off, as in `parinn status`. A start records
    /// its new device seat before it places the device key, so while one is
    /// staged the number is left out and the next round looks again.
    fn device(
        &self,
        home: &Home,
        store: &Store,
    ) -> Result<(Option<WriterId>, Option<i64>), AdminError> {
        let seats = store.seat_count()?;
        if let Some(last) = self.last.filter(|last| last.seats == Some(seats)) {
            return Ok((Some(last.device), last.seats));
        }
        // Read before the device key: a start clears it once that is placed.
        let staged = home.staged().exists();
        let node = Node::find(home, store).ok();

        Ok((
            node.map(|node| node.device_writer()),
            (!staged).then_some(seats),
        ))
    }

    /// Keeps what a round read. Where it could not, what was read last
    /// stands, so that no failure turns capture on or off, and this gives
    /// why, once until a round can read it (I6).
    pub(super) fn keep(&mut self, read: Result<LastRead, AdminError>) -> Option<AdminError> {
        let told = std::mem::replace(&mut self.unread, read.is_err());

        match read {
            Ok(read) => {
                self.last = Some(read);
                None
            }
            Err(error) => (!told).then_some(error),
        }
    }
}

#[cfg(test)]
mod tests;
