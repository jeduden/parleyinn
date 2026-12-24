//! Whose tombstone says why content is gone (ADM-07, RCL-06): the one
//! rule the reading of an event and `parinn verify` both ask, so what
//! one of them calls a loss the other does not pass over.
//!
//! This node records its own tombstones in the personal room, and no
//! other explains a loss of what it recorded or ingested. What another
//! node's device key certified, a node clone's aside, may have been
//! purged on any node whose copy brought it, under a tombstone in a room
//! of that node's (ADM-06). A copy may also hold events its node had
//! itself received and that yet another node had purged, and nothing in
//! the record says by which way they went. So a tombstone in any device
//! seat held here explains the loss, a third node's too. One in a run
//! seat explains nothing: no run purges.
//!
//! A writer is told by the key that certified it, not by its origin:
//! after a node identity change this node's own read `peer` too
//! (REC-24). One of a key that no device seat held here shows to be
//! another node's is read as this node's, so its loss is told as one.

use std::collections::BTreeSet;

use key::certificate::SeatCertificate;
use key::signing::PublicKey;
use record::digest::Digest;
use record::id::WriterId;
use store::{Store, StoredSeat};

use crate::AdminError;
use crate::origin::{device_keys_of_other_nodes, is_device_seat, personal_room};
use crate::quarantine::device_writers;

/// The writers of the device seats whose tombstones explain a loss.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TombstoneWriters {
    /// Those of the personal room, the genesis seat's first.
    personal: Vec<WriterId>,
    /// Those of every room held here.
    every: Vec<WriterId>,
    /// The fingerprints of the device keys shown to be other nodes'.
    others: BTreeSet<Digest>,
}

impl TombstoneWriters {
    /// Those `store` holds for the node whose device key is `node_key`.
    /// Where that key's own device seat is not found there is no
    /// personal room to ask, and no tombstone explains a loss.
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    pub fn load(store: &Store, node_key: &PublicKey) -> Result<Self, AdminError> {
        let Some(room) = personal_room(store, node_key)? else {
            return Ok(Self::default());
        };
        let seats = store.seats()?;

        Ok(Self {
            personal: device_writers(store, room)?,
            every: seats
                .iter()
                .filter(|seat| is_device_seat(seat))
                .map(|seat| seat.writer)
                .collect(),
            others: device_keys_of_other_nodes(store, node_key)?,
        })
    }

    /// The writers whose tombstones explain a loss in the writer of
    /// `seat`.
    #[must_use]
    pub fn of(&self, seat: &StoredSeat) -> &[WriterId] {
        let of_another_node = SeatCertificate::from_value(&seat.certificate)
            .is_ok_and(|cert| self.others.contains(&cert.certifying_key.fingerprint()));
        if of_another_node {
            &self.every
        } else {
            &self.personal
        }
    }
}

#[cfg(test)]
mod tests;
