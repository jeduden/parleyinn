//! `pin_list` (§9.2, RCL-01): the qualifying pins that restore to the
//! calling agent, then the pin candidates it proposed, in the envelope.
//!
//! A pin is served as the event of the version it restores by, and a
//! candidate as its own event, whose kind marks it, so each has the
//! closed fields of any recalled event. Unlike a restore block, this is a
//! path every quarantine holds back (I5): a version one holds shows as a
//! quarantine marker even while the pin still restores by it.
//!
//! A call stops at the per-call cap with a cursor, which names the pin or
//! candidate to go on from (RCL-03).
//!
//! The pins of a room the call names are not served yet (LANE-27).

use std::collections::BTreeSet;

use administration::pin;
use envelope::{Envelope, QuarantineMarker, tokens};
use record::id::{Address, WriterId};
use serde_json::{Value, json};
use store::{Stored, StoredSeat};

use crate::cursor::{BAD_CURSOR, Cursor};
use crate::expand::CAP;
use crate::refusal::{Refusal, unread};
use crate::scope::Scope;
use crate::stats::unbound_default;
use crate::{KeySet, Note, Served, Server, Unread};

/// Why no pin can be read: for the log alone.
const NO_DEVICE_SEAT: &str = "the record holds no device seat of this node in its personal room";

/// The estimated model tokens of an envelope with no item, its cursor the
/// longest there is and of the text that costs most.
fn around() -> u64 {
    let empty = Envelope {
        truncated: true,
        next_cursor: Some("0a".repeat(Cursor::LONGEST)),
        ..Envelope::default()
    };

    tokens::estimate(&empty.render())
}

/// What a call has gathered within its cap.
struct Listing {
    left: u64,
    envelope: Envelope,
}

impl Listing {
    /// Whether what costs `cost`, and the comma that joins it, goes in: the
    /// first does whatever it costs, so a call makes progress. A pin's or a
    /// candidate's text keeps each well within the cap (PIN-03).
    fn takes(&mut self, cost: u64) -> bool {
        let empty = self.envelope.items.is_empty() && self.envelope.quarantine_markers.is_empty();
        let fits = cost < self.left || empty;
        if fits {
            self.left = self.left.saturating_sub(cost + 1);
        }

        fits
    }

    /// Ends the call before the event at `address`, for its cursor to go on
    /// from.
    fn stop_at(&mut self, address: Address) {
        let next = Cursor {
            writer: address.writer,
            seq: address.seq,
            offset: 0,
            to: address.seq,
        };
        self.envelope.truncated = true;
        self.envelope.next_cursor = Some(next.encode());
    }
}

/// What of `addresses` a call lists that goes on from `cursor`, where
/// given: one that names none of them is refused, as a pin unpinned since
/// the last call is.
fn rest(addresses: Vec<Address>, cursor: Option<Cursor>) -> Result<Vec<Address>, &'static str> {
    let Some(cursor) = cursor else {
        return Ok(addresses);
    };
    let from = Address::new(cursor.writer, cursor.seq);
    let at = addresses.iter().position(|a| *a == from);

    Ok(addresses[at.ok_or(BAD_CURSOR)?..].to_vec())
}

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
        let cursor = match &arguments["cursor"] {
            Value::Null => None,
            Value::String(text) => Some(Cursor::decode(text)?),
            _ => return Err(BAD_CURSOR.into()),
        };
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
            self.own_pins(&scope, run, cursor)?
        };
        if envelope.truncated {
            self.notes.borrow_mut().push(Note::Truncated("pin_list"));
        }

        Ok(Served {
            envelope,
            scope: Some(scope.name),
        })
    }

    /// The pins that restore to the run `run`, an intent first, then the
    /// pin candidates it proposed. With no run, those of the personal
    /// room, which restore to every run, and no candidate. They begin where
    /// `cursor` says and end at the cap.
    fn own_pins(
        &self,
        scope: &Scope,
        run: Option<&str>,
        cursor: Option<Cursor>,
    ) -> Result<Envelope, Refusal> {
        let keys =
            KeySet::load(&self.store, &self.node.device_key).map_err(unread(Unread::Record))?;
        let device = keys.device_writer().ok_or_else(|| Refusal::Unread {
            what: Unread::Record,
            cause: NO_DEVICE_SEAT.to_owned(),
        })?;
        let quarantine = self.quarantine()?;
        let mut listing = Listing {
            left: CAP.saturating_sub(around()),
            envelope: Envelope::default(),
        };
        for address in rest(self.own_addresses(device, scope, run)?, cursor)? {
            let (stored, seat) = self.stored_at(address)?;
            if quarantine.holds(address).map_err(unread(Unread::Record))? {
                let marker = QuarantineMarker {
                    range: address.full(&seat.room),
                };
                if !listing.takes(marker.tokens()) {
                    listing.stop_at(address);
                    break;
                }
                listing.envelope.quarantine_markers.push(marker);
                continue;
            }
            let item = self.event_item(&stored, &seat, &keys, scope, 0)?;
            if !listing.takes(item.tokens()) {
                listing.stop_at(address);
                break;
            }
            listing.envelope.items.push(item);
        }

        Ok(listing.envelope)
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
