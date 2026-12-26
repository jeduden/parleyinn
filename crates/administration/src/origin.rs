//! Origin (PRV-13, RCL-09): where an event came from, derived from the
//! record and the node's key set alone, never read from a stored value,
//! and never changed by a quarantine or its release (I10). In PRV-13's
//! order an event is `bundle` or `peer` when an arrival event this node
//! recorded names it, `ingested` in the writer of an ingest seat, then
//! `witnessed`, else `peer`. A backup restore records arrival events, but
//! nothing here reads one yet: no key of this node's own certified a
//! writer it reinstates, so each reads `peer` without them. So only
//! `ingested`, `witnessed` and the `peer` fallback arise. The reading
//! comes with reinstating this node's own writers (M3), then with peers
//! (M8) and bundles (M9), for which [`Origin::Bundle`] is reserved.
//!
//! A writer reads `ingested` or `witnessed` only when a key of this
//! node's own certified its seat and that key's device seat holds the
//! seat's certificate record (PRV-16). A node's own keys are the device
//! keys whose log begins with their `minted` and that no node identity
//! change replaced: after a node identity change (REC-24) the replaced
//! key's writers read `peer`, and so do the new key's until a confirm
//! counted under PRV-16 names its inception, which no M1 command makes.
//! Only a change that begins a device seat of the personal room replaces
//! a key, as REC-24 records it there. What a device seat in any other
//! room says, such as another node's a copy brings, replaces none.

use std::collections::{BTreeMap, BTreeSet};

use key::certificate::{SeatCertificate, SeatKind};
use key::key_event::NodeIdentityChange;
use key::signing::PublicKey;
use record::digest::Digest;
use record::event::EventKind;
use record::id::{Address, RoomId, Seq, WriterId};
use store::{Store, StoreError, Stored, StoredSeat};

use crate::node::{begins_genesis, holds_inception};

/// Where an event came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    Witnessed,
    Ingested,
    Bundle,
    Peer,
}

impl Origin {
    /// The origin's name, as the envelope and the kept origins show it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Witnessed => "witnessed",
            Self::Ingested => "ingested",
            Self::Bundle => "bundle",
            Self::Peer => "peer",
        }
    }
}

/// This node's key set, as far as origin reads it: the device keys of
/// its own, and the certificate records each one's device seat holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeySet {
    /// The writer of the device seat of this node's key, while the key
    /// is one of its own.
    device: Option<WriterId>,
    /// The certificate records of each own device key's device seat, by
    /// the key's fingerprint: the certificate's digest and its writer.
    records: BTreeMap<Digest, BTreeSet<(String, String)>>,
}

impl KeySet {
    /// The key set `store` holds for the node whose device key is
    /// `node_key`: that key alone, and only while its device seat begins
    /// with its `minted` and no node identity change that begins a device
    /// seat of the same room, the personal room, replaced it. A device
    /// log of another node's, held in the store, is no key of this one's.
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    pub fn load(store: &Store, node_key: &PublicKey) -> Result<Self, StoreError> {
        let fingerprint = node_key.fingerprint();
        let mut device = None;
        // The rooms whose device seats begin with a change from the key.
        let mut replaced_in = BTreeSet::new();
        for seat in store.device_seats()? {
            let Some(cert) = SeatCertificate::from_value(&seat.certificate)
                .ok()
                .filter(|c| c.seat_kind == SeatKind::Device && c.check().is_ok())
            else {
                continue;
            };
            let first = store.event(Address::new(seat.writer, Seq::FIRST))?;
            if cert.certifying_key == *node_key && begins_genesis(first.as_ref(), node_key) {
                device = Some((seat.writer, cert.room));
            }
            if identity_change(first.as_ref()).is_some_and(|c| c.replaces == fingerprint) {
                replaced_in.insert(cert.room);
            }
        }
        let mut records = BTreeMap::new();
        let device = device
            .filter(|(_, room)| !replaced_in.contains(room))
            .map(|(writer, _)| writer);
        if let Some(writer) = device {
            records.insert(fingerprint, certificate_records(store, writer)?);
        }

        Ok(Self { device, records })
    }

    /// The writer of the device seat of this node's key: the one whose
    /// principal acts this node's principal took. None when the key is
    /// not one of the node's own (REC-24).
    #[must_use]
    pub fn device_writer(&self) -> Option<WriterId> {
        self.device
    }

    /// The origin of the writer of `seat`.
    #[must_use]
    pub fn origin_of(&self, seat: &StoredSeat) -> Origin {
        let certified = SeatCertificate::from_value(&seat.certificate)
            .ok()
            .filter(|c| c.check().is_ok() && c.writer_id() == seat.writer && c.room == seat.room);
        let Some(cert) = certified else {
            return Origin::Peer;
        };
        let recorded = self
            .records
            .get(&cert.certifying_key.fingerprint())
            .is_some_and(|r| r.contains(&(cert.digest().to_hex(), seat.writer.to_string())));
        match (recorded, cert.ingest_seat) {
            (false, _) => Origin::Peer,
            (true, true) => Origin::Ingested,
            (true, false) => Origin::Witnessed,
        }
    }
}

/// The seats this node recorded or ingested, told by the key that
/// certified each: the node's device key, and each device key a node
/// identity change replaced on the way to it (REC-24). It says nothing
/// of origin or trust, which [`KeySet`] alone derives: after a node
/// identity change the new key's writers read `peer` until a confirm,
/// yet this node recorded them, and what it recorded before the change
/// still tells what ran (ENG-42, REC-29).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceKeys {
    current: KeySet,
    replaced: KeySet,
    /// The writers of the device seats of the replaced keys.
    replaced_devices: Vec<WriterId>,
}

/// A device seat whose log holds its key's inception.
struct DeviceSeat {
    writer: WriterId,
    room: RoomId,
    key: PublicKey,
    /// The key its log's node identity change event says it replaced.
    replaces: Option<Digest>,
}

impl DeviceKeys {
    /// The device keys `store` holds for the node whose device key is
    /// `node_key`. A replaced key is one the chain of node identity
    /// change events leads to from that key's device seat.
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    pub fn load(store: &Store, node_key: &PublicKey) -> Result<Self, StoreError> {
        let fingerprint = node_key.fingerprint();
        let seats = device_seats(store)?;
        let mut found = Self::default();
        let seat_of = |key| seats.iter().find(|s| s.key.fingerprint() == key);
        let chain =
            std::iter::successors(seat_of(fingerprint), |seat| seat.replaces.and_then(seat_of));
        // Each step takes one seat, so a chain that loops ends too.
        for seat in chain.take(seats.len()) {
            let records = certificate_records(store, seat.writer)?;
            let key = seat.key.fingerprint();
            if key == fingerprint {
                found.current.device = Some(seat.writer);
                found.current.records.insert(key, records);
            } else {
                found.replaced_devices.push(seat.writer);
                found.replaced.records.insert(key, records);
            }
        }

        Ok(found)
    }

    /// The writer of the device seat of the node's device key.
    #[must_use]
    pub fn device_writer(&self) -> Option<WriterId> {
        self.current.device
    }

    /// The writers of the device seats of the node's device key and of
    /// each key it replaced, the latest key's first.
    pub fn device_writers(&self) -> impl Iterator<Item = WriterId> {
        let replaced = self.replaced_devices.iter().copied();

        self.device_writer().into_iter().chain(replaced)
    }

    /// Whether the node's device key certified `seat`, and its device
    /// seat holds the certificate record.
    #[must_use]
    pub fn certified(&self, seat: &StoredSeat) -> bool {
        self.current.origin_of(seat) != Origin::Peer
    }

    /// Whether a replaced key certified `seat`, and its device seat
    /// holds the certificate record.
    #[must_use]
    pub fn certified_by_replaced_key(&self, seat: &StoredSeat) -> bool {
        self.replaced.origin_of(seat) != Origin::Peer
    }
}

/// The fingerprints of the device keys `store` shows to be other nodes':
/// each whose device seat, its log beginning with the key's inception,
/// lies in a room other than the personal room of the node whose device
/// key is `node_key`. The inception matters: a device seat of that node's
/// may lie in any room it joined, but each whose log begins with a key's
/// inception lies in the personal room, and so does a node clone's
/// (REC-24), so no key of theirs is among these. The set is empty where
/// that key's own device seat is not found: no room is then known to be
/// another node's. It reads no whole log.
///
/// # Errors
///
/// Fails when the store does.
pub fn device_keys_of_other_nodes(
    store: &Store,
    node_key: &PublicKey,
) -> Result<BTreeSet<Digest>, StoreError> {
    let seats = device_seats(store)?;
    let Some(own) = seats.iter().find(|seat| seat.key == *node_key) else {
        return Ok(BTreeSet::new());
    };

    Ok(seats
        .iter()
        .filter(|seat| seat.room != own.room)
        .map(|seat| seat.key.fingerprint())
        .collect())
}

/// The personal room of the node whose device key is `node_key`: the one
/// the key's device seat lies in, its log holding the key's inception.
/// None where that seat is not found.
pub(crate) fn personal_room(
    store: &Store,
    node_key: &PublicKey,
) -> Result<Option<RoomId>, StoreError> {
    let seats = device_seats(store)?;

    Ok(seats
        .iter()
        .find(|seat| seat.key == *node_key)
        .map(|seat| seat.room))
}

/// The device keys whose inception a device seat in `store` holds: this
/// node's own, and those of each node whose backup was reinstated.
pub(crate) fn device_keys(store: &Store) -> Result<Vec<PublicKey>, StoreError> {
    Ok(device_seats(store)?.into_iter().map(|s| s.key).collect())
}

/// The device seats in `store` that lie in their node's personal room, by
/// writer id: each whose log holds its key's inception. One in a room its
/// principal created holds none (LANE-35).
pub(crate) fn personal_device_seats(store: &Store) -> Result<Vec<StoredSeat>, StoreError> {
    let personal: BTreeSet<WriterId> = device_seats(store)?.iter().map(|s| s.writer).collect();
    let mut seats = store.device_seats()?;
    seats.retain(|seat| personal.contains(&seat.writer));

    Ok(seats)
}

/// The device seats in `store` whose logs hold their key's inception.
fn device_seats(store: &Store) -> Result<Vec<DeviceSeat>, StoreError> {
    let mut found = Vec::new();
    for seat in store.device_seats()? {
        let Some(cert) = SeatCertificate::from_value(&seat.certificate)
            .ok()
            .filter(|c| c.seat_kind == SeatKind::Device && c.check().is_ok())
        else {
            continue;
        };
        let first = store.event(Address::new(seat.writer, Seq::FIRST))?;
        let second_seq = Seq::FIRST.next().unwrap_or(Seq::FIRST);
        let second = store.event(Address::new(seat.writer, second_seq))?;
        if !holds_inception(first.as_ref(), second.as_ref(), &cert.certifying_key) {
            continue;
        }
        found.push(DeviceSeat {
            writer: seat.writer,
            room: cert.room,
            key: cert.certifying_key,
            replaces: identity_change(first.as_ref()).map(|c| c.replaces),
        });
    }

    Ok(found)
}

/// The node identity change event `event` holds, when it is one.
pub(crate) fn identity_change(event: Option<&Stored>) -> Option<NodeIdentityChange> {
    event
        .filter(|s| s.link.header.kind == EventKind::NodeIdentityChange)
        .and_then(|s| s.content.as_ref())
        .and_then(|c| NodeIdentityChange::from_value(c).ok())
}

/// Whether the certificate of `seat` names a device seat, as opposed to
/// a run seat: only a device seat records the operator and structural
/// events the trust policy trusts (PRV-02).
#[must_use]
pub fn is_device_seat(seat: &StoredSeat) -> bool {
    SeatCertificate::from_value(&seat.certificate).is_ok_and(|c| c.seat_kind == SeatKind::Device)
}

/// The certificate records the device seat of the writer `device` holds:
/// each one's certificate digest and writer. It reads no other event of
/// its log.
fn certificate_records(
    store: &Store,
    device: WriterId,
) -> Result<BTreeSet<(String, String)>, StoreError> {
    let mut held = BTreeSet::new();
    store.visit_log(
        device,
        &|kind, _| kind == EventKind::CertificateRecord,
        &mut |event| {
            held.extend(event.content.as_ref().and_then(|c| {
                let (digest, writer) = (c["certificate"].as_str()?, c["writer"].as_str()?);
                Some((digest.to_owned(), writer.to_owned()))
            }));
        },
    )?;

    Ok(held)
}

/// The origin of every writer with a seat in `store`, for the node whose
/// device key is `node_key`.
///
/// # Errors
///
/// Fails when the store does.
pub fn derive(
    store: &Store,
    node_key: &PublicKey,
) -> Result<BTreeMap<WriterId, Origin>, StoreError> {
    let keys = KeySet::load(store, node_key)?;

    Ok(store
        .seats()?
        .iter()
        .map(|seat| (seat.writer, keys.origin_of(seat)))
        .collect())
}

#[cfg(test)]
mod tests;
