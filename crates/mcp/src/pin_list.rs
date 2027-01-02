//! `pin_list` (§9.2, RCL-01): the qualifying pins that restore to the
//! calling agent, then the pin candidates it proposed, in the envelope.
//!
//! A pin is served as the event of the version it restores by, and a
//! candidate as its own event, whose kind marks it, so each has the
//! closed fields of any recalled event. Unlike a restore block, this is a
//! path every quarantine holds back (I5): a version one holds shows as a
//! quarantine marker even while the pin still restores by it.
//!
//! The pins of a room the call names are not served yet (LANE-27).

use std::collections::BTreeSet;

use administration::pin;
use envelope::{Envelope, QuarantineMarker};
use record::id::{Address, WriterId};
use serde_json::{Value, json};
use store::{Stored, StoredSeat};

use crate::refusal::{Refusal, unread};
use crate::scope::Scope;
use crate::stats::unbound_default;
use crate::{KeySet, Served, Server, Unread};

/// Why no pin can be read: for the log alone.
const NO_DEVICE_SEAT: &str = "the record holds no device seat of this node in its personal room";

impl Server {
    /// `pin_list`: without `room`, whatever scope the call names, the
    /// pins that restore to the calling agent and its pending pin
    /// candidates. With `room`, an envelope with no item: its pins are
    /// not served yet.
    pub(crate) fn pin_list(
        &mut self,
        arguments: &Value,
        run: Option<&str>,
    ) -> Result<Served, Refusal> {
        // A room alone asks for that room's pins (§9.2): the scope `room`.
        let mut arguments = arguments.clone();
        let names_a_room = !arguments["room"].is_null();
        if arguments["scope"].is_null() && names_a_room {
            arguments["scope"] = json!("room");
        }
        let (arguments, chosen) = unbound_default(arguments, run);
        let scope = self.scope_of(&arguments, run, "pin_list")?;
        if !chosen {
            self.note_extended("pin_list", &scope);
        }
        let envelope = if names_a_room {
            self.quarantine()?;
            Envelope::default()
        } else {
            self.own_pins(&scope, run)?
        };

        Ok(Served {
            envelope,
            scope: Some(scope.name),
        })
    }

    /// The pins that restore to the run `run`, an intent first, then the
    /// pin candidates it proposed. With no run, those of the personal
    /// room, which restore to every run, and no candidate.
    fn own_pins(&self, scope: &Scope, run: Option<&str>) -> Result<Envelope, Refusal> {
        let keys =
            KeySet::load(&self.store, &self.node.device_key).map_err(unread(Unread::Record))?;
        let device = keys.device_writer().ok_or_else(|| Refusal::Unread {
            what: Unread::Record,
            cause: NO_DEVICE_SEAT.to_owned(),
        })?;
        let quarantine = self.quarantine()?;
        let mut envelope = Envelope::default();
        for address in self.own_addresses(device, scope, run)? {
            let (stored, seat) = self.stored_at(address)?;
            if quarantine.holds(address).map_err(unread(Unread::Record))? {
                let range = address.full(&seat.room);
                envelope.quarantine_markers.push(QuarantineMarker { range });
                continue;
            }
            let item = self.event_item(&stored, &seat, &keys, scope, 0)?;
            envelope.items.push(item);
        }

        Ok(envelope)
    }

    /// The event at `address` and the seat of its writer. The record named
    /// that address just before, so that it lacks either is a failed read.
    fn stored_at(&self, address: Address) -> Result<(Stored, StoredSeat), Refusal> {
        let stored = self.store.event(address);
        let stored = stored.map_err(unread(Unread::RecordAtAddress))?;
        let seat = self.store.seat(address.writer);
        let seat = seat.map_err(unread(Unread::Record))?;

        stored.zip(seat).ok_or_else(|| Refusal::Unread {
            what: Unread::RecordAtAddress,
            cause: format!("no event or no seat at {address}"),
        })
    }

    /// Where the record holds the version each of those pins restores by,
    /// then each of those candidates.
    fn own_addresses(
        &self,
        device: WriterId,
        scope: &Scope,
        run: Option<&str>,
    ) -> Result<Vec<Address>, Refusal> {
        let rooms: BTreeSet<_> = self
            .calling(run)
            .rooms_of(scope)
            .map_err(unread(Unread::Record))?;
        let pins = pin::qualifying_in(&self.store, self.node, device, &rooms)
            .map_err(unread(Unread::Record))?;
        let candidates = pin::candidates(&self.store, device).map_err(unread(Unread::Record))?;
        let proposed = candidates
            .iter()
            .filter(|c| run.is_some() && c.run.as_deref() == run)
            .map(|c| c.address);

        Ok(pins
            .iter()
            .map(|p| Address::new(p.writer, p.current))
            .chain(proposed)
            .collect())
    }
}

#[cfg(test)]
mod tests;
