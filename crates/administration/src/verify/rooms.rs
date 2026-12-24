//! Room ids in the record (LANE-35): each derives from its create room
//! act's seat's key and the nonce the act records.

use std::collections::BTreeMap;

use key::certificate::SeatCertificate;
use key::signing::PublicKey;
use record::digest::unhex;
use record::event::EventKind;
use record::id::{Address, RoomId, WriterId};
use serde_json::Value;
use store::Stored;

/// The room a create room act names, when its id derives from the seat
/// key `seat_key` and the nonce the act records.
pub(super) fn derived_room(seat_key: &PublicKey, act: &Value) -> Option<RoomId> {
    let nonce = act["nonce"].as_str().and_then(|n| unhex(n).ok())?;
    let room = RoomId::derive(seat_key.as_bytes(), &nonce);

    (act["room"].as_str() == Some(room.to_string().as_str())).then_some(room)
}

/// The create room acts that name a room their seat does not derive.
pub(super) fn void_create_room_acts(
    certs: &BTreeMap<WriterId, SeatCertificate>,
    held: &BTreeMap<WriterId, Vec<Stored>>,
) -> Vec<Address> {
    let mut void = Vec::new();
    for (writer, log) in held {
        let acts = log
            .iter()
            .filter(|s| s.link.header.kind == EventKind::CreateRoom);
        for stored in acts {
            let derived = certs
                .get(writer)
                .zip(stored.content.as_ref())
                .is_some_and(|(cert, act)| derived_room(&cert.seat_key, act) == Some(cert.room));
            if !derived {
                void.push(stored.link.header.address);
            }
        }
    }

    void
}
