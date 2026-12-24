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
/// personal room does (PRV-12) and one in a room its principal created,
/// whose log begins with the create room act (LANE-35), does not.
struct Personal {
    writer: WriterId,
    room: RoomId,
    key: Digest,
    /// The key its log's node identity change says it replaced.
    replaces: Option<Digest>,
    /// The writers its log's arrival events name.
    arrived: BTreeSet<String>,
}

/// The writer of `store`'s one personal-room device seat that accounts for
/// every other one there: its own log, and those of the device seats it
/// says a node identity change replaced (ADM-06), name each as arrived from
/// another node (PRV-13). What another node's log says never tells it (I8):
/// where that claims as much, no seat is told.
fn left(store: &Store) -> Result<Option<WriterId>, AdminError> {
    let seats = store.seats()?;
    let mut personal = Vec::new();
    for seat in &seats {
        // One whose certificate does not read may be the current one's.
        let cert = SeatCertificate::from_value(&seat.certificate)?;
        if cert.seat_kind == SeatKind::Device {
            personal.extend(personal_seat(store, seat.writer, &cert)?);
        }
    }
    let left: Vec<WriterId> = personal
        .iter()
        .filter(|seat| accounts_for_all(seat, &personal))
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

/// Whether each of `personal` is `seat`, one that node identity changes in
/// its room led from to `seat`, or one these logs name as arrived.
fn accounts_for_all(seat: &Personal, personal: &[Personal]) -> bool {
    let mut own = vec![seat];
    let mut last = seat;
    while let Some(before) = personal.iter().find(|s| {
        last.replaces == Some(s.key)
            && s.room == seat.room
            && own.iter().all(|o| o.writer != s.writer)
    }) {
        own.push(before);
        last = before;
    }

    personal.iter().all(|s| {
        let writer = s.writer.to_string();
        own.iter()
            .any(|o| o.writer == s.writer || o.arrived.contains(&writer))
    })
}

/// The device seat of `writer`, certified by `cert`, when its log holds the
/// inception of the key that certified it. A key event or node identity
/// change that does not read fails: it may be the one that decides.
fn personal_seat(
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
    let arrivals = store.contents(writer, EventKind::Arrival)?;

    Ok(Some(Personal {
        writer,
        room: cert.room,
        key: key.fingerprint(),
        replaces: change.map(|c| c.replaces),
        arrived: arrivals
            .iter()
            .filter_map(|(_, content)| content["writer"].as_str().map(str::to_owned))
            .collect(),
    }))
}

#[cfg(test)]
mod tests;
