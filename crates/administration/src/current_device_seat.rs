//! The node's current device seat (REC-24), found also in a home that no
//! longer holds its device key, as once `parinn uninstall`
//! removed it: whether capture is on derives from its acts (ADM-02).

use std::collections::BTreeSet;

use key::certificate::{SeatCertificate, SeatKind};
use key::key_event::{KeyEvent, NodeIdentityChange};
use key::key_store::{Entry, KeyStore};
use key::signing::SeatKey;
use record::digest::Digest;
use record::event::EventKind;
use record::id::{RoomId, WriterId};
use store::Store;

use crate::AdminError;
use crate::home::Home;
use crate::node::Node;

/// The writer of the current device seat of `home`'s node, whose store is
/// `store`: the one its device key certified, or, where that key is gone or
/// does not read, the one [`by_seat_key`] tells, which is the same. None
/// before the node's first start, when the store holds no seat.
///
/// # Errors
///
/// Fails when the store does not read, and when neither the device key nor
/// a seat key tells one device seat.
pub fn current_device_writer(home: &Home, store: &Store) -> Result<Option<WriterId>, AdminError> {
    let keys = home.key_store();

    match Node::find_in(keys.as_ref(), store) {
        Ok(node) => Ok(Some(node.device_writer())),
        Err(_) => by_seat_key(keys.as_ref(), store),
    }
}

/// A device seat whose log holds its key's inception, as one in its node's
/// personal room does (PRV-12) and one in a room its principal created,
/// whose log begins with the create room act (LANE-35), does not.
struct Personal {
    writer: WriterId,
    room: RoomId,
    key: Digest,
    /// Whether the home's key store holds the seat's key, as it does for
    /// this node's seats alone (SEC-10).
    held: bool,
    /// The key its log's node identity change says it replaced.
    replaces: Option<Digest>,
    /// The writers its log's arrival events name.
    arrived: BTreeSet<String>,
}

/// The writer of `store`'s one personal-room device seat whose key `keys`
/// holds and that no node identity change left (ADM-06), so that no log
/// another node wrote makes its seat the node's (I8). The only one there is
/// the node's with or without its key, as once `parinn uninstall` removed
/// every key: another node's log is stored only together with an arrival
/// event in this node's own device seat (PRV-13), so it is never alone.
fn by_seat_key(keys: &dyn KeyStore, store: &Store) -> Result<Option<WriterId>, AdminError> {
    let seats = store.seats()?;
    let mut personal = Vec::new();
    for seat in &seats {
        // One whose certificate does not read may be the current one's.
        let cert = SeatCertificate::from_value(&seat.certificate)?;
        if cert.seat_kind == SeatKind::Device {
            personal.extend(personal_seat(keys, store, seat.writer, &cert)?);
        }
    }

    match current(&personal) {
        None if seats.is_empty() => Ok(None),
        None => Err(AdminError::Node(
            "neither a device key nor a seat key tells which device seat is the node's",
        )),
        told => Ok(told),
    }
}

/// The writer of the current one among `personal`, where one is told.
fn current(personal: &[Personal]) -> Option<WriterId> {
    if let [only] = personal {
        return Some(only.writer);
    }
    let mut told = personal
        .iter()
        .filter(|seat| seat.held && !replaced(seat, personal));

    told.next()
        .filter(|_| told.next().is_none())
        .map(|seat| seat.writer)
}

/// Whether a node identity change in its room left `seat`. One in a log
/// that `seat`'s own log says arrived from another node, as a clone of this
/// home makes it, left the clone's seat, not this one (PRV-13).
fn replaced(seat: &Personal, personal: &[Personal]) -> bool {
    personal.iter().any(|s| {
        s.replaces == Some(seat.key)
            && s.room == seat.room
            && !seat.arrived.contains(&s.writer.to_string())
    })
}

/// The device seat of `writer`, certified by `cert`, when its log holds the
/// inception of the key that certified it. A key event, node identity
/// change or arrival event that does not read fails, as does a seat key: it
/// may be the one that decides.
fn personal_seat(
    keys: &dyn KeyStore,
    store: &Store,
    writer: WriterId,
    cert: &SeatCertificate,
) -> Result<Option<Personal>, AdminError> {
    let key = &cert.certifying_key;
    let mut minted = false;
    for (_, content) in store.contents(writer, EventKind::KeyEvent)? {
        minted |= KeyEvent::from_value(&content)?.check_minted(key).is_ok();
    }
    if !minted {
        return Ok(None);
    }
    let changes = store.contents(writer, EventKind::NodeIdentityChange)?;
    let change = changes
        .first()
        .map(|(_, content)| NodeIdentityChange::from_value(content))
        .transpose()?;
    let arrived = store
        .contents(writer, EventKind::Arrival)?
        .iter()
        .map(|(_, content)| content["writer"].as_str().map(str::to_owned))
        .collect::<Option<_>>()
        .ok_or(AdminError::Node("an arrival event names no writer"))?;
    let held = match SeatKey::fetch(keys, &Entry::seat(cert.seat_id())) {
        Ok(_) => true,
        Err(e) if e.is_missing() => false,
        Err(e) => return Err(e.into()),
    };

    Ok(Some(Personal {
        writer,
        room: cert.room,
        key: key.fingerprint(),
        held,
        replaces: change.map(|c| c.replaces),
        arrived,
    }))
}

#[cfg(test)]
mod tests;
