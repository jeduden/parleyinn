//! The node's current device seat (REC-24), found also in a home that no
//! longer holds its device key, as once `parinn uninstall`
//! removed it: whether capture is on derives from its acts (ADM-02).

use std::collections::BTreeSet;

use key::certificate::{SeatCertificate, SeatKind};
use key::key_event::{KeyEvent, NodeIdentityChange};
use record::digest::Digest;
use record::event::EventKind;
use record::id::{RoomId, WriterId};
use store::Store;

use crate::AdminError;
use crate::home::Home;
use crate::node::Node;

/// The writer of the current device seat of `home`'s node, whose store is
/// `store`: the one its device key certified, or, where that key is gone or
/// does not read, the one the record alone leaves (see [`left`]), which is
/// the same. None before the node's first start, when the store holds no
/// seat.
///
/// # Errors
///
/// Fails when the store does not read, and when neither the device key nor
/// the record tells one device seat.
pub fn current_device_writer(home: &Home, store: &Store) -> Result<Option<WriterId>, AdminError> {
    Node::find(home, store).map_or_else(|_| left(store), |node| Ok(Some(node.device_writer())))
}

/// A device seat whose log holds its key's inception, as one in its node's
/// personal room does and one in a room its principal created does not
/// (LANE-35).
struct Personal {
    writer: WriterId,
    room: RoomId,
    key: Digest,
    /// The key its log's node identity change says it replaced.
    replaces: Option<Digest>,
}

/// The writer of `store`'s one personal-room device seat that neither a
/// node identity change in its own room replaced nor an arrival event names:
/// a device seat has no say after a change left it (ADM-06), and one of
/// another node reached this one with an arrival event (PRV-13, I8).
fn left(store: &Store) -> Result<Option<WriterId>, AdminError> {
    let seats = store.seats()?;
    let mut personal = Vec::new();
    let mut arrived = BTreeSet::new();
    for seat in &seats {
        // One whose certificate does not read may be the current one's.
        let cert = SeatCertificate::from_value(&seat.certificate)?;
        if cert.seat_kind == SeatKind::Device {
            personal.extend(personal_seat(store, seat.writer, &cert)?);
            arrived.extend(arrived_by(store, seat.writer)?);
        }
    }
    let replaced = |seat: &Personal| {
        personal
            .iter()
            .any(|s| s.replaces == Some(seat.key) && s.room == seat.room)
    };
    let left: Vec<WriterId> = personal
        .iter()
        .filter(|seat| !replaced(seat) && !arrived.contains(&seat.writer.to_string()))
        .map(|seat| seat.writer)
        .collect();

    match left.as_slice() {
        [] if seats.is_empty() => Ok(None),
        [writer] => Ok(Some(*writer)),
        _ => Err(AdminError::Node(
            "neither a device key nor the store tells which device seat is the node's",
        )),
    }
}

/// The device seat of `writer`, certified by `cert`, when its log holds the
/// inception of the key that certified it.
fn personal_seat(
    store: &Store,
    writer: WriterId,
    cert: &SeatCertificate,
) -> Result<Option<Personal>, AdminError> {
    let key = &cert.certifying_key;
    let minted = store
        .contents(writer, EventKind::KeyEvent)?
        .iter()
        .any(|(_, c)| KeyEvent::from_value(c).is_ok_and(|e| e.check_minted(key).is_ok()));
    if !minted {
        return Ok(None);
    }
    let changes = store.contents(writer, EventKind::NodeIdentityChange)?;

    Ok(Some(Personal {
        writer,
        room: cert.room,
        key: key.fingerprint(),
        replaces: changes
            .first()
            .and_then(|(_, c)| NodeIdentityChange::from_value(c).ok())
            .map(|c| c.replaces),
    }))
}

/// The writers whose events the arrival events in `device`'s log name.
fn arrived_by(store: &Store, device: WriterId) -> Result<Vec<String>, AdminError> {
    let arrivals = store.contents(device, EventKind::Arrival)?;

    Ok(arrivals
        .iter()
        .filter_map(|(_, content)| content["writer"].as_str().map(str::to_owned))
        .collect())
}

#[cfg(test)]
mod tests;
