//! Origin (PRV-13, RCL-09): where an event came from, derived from the
//! record and the node's key set alone, never read from a stored value,
//! and never changed by a quarantine or its release (I10). In PRV-13's
//! order an event is `bundle` or `peer` when an arrival event this node
//! recorded names it, `ingested` in the writer of an ingest seat, then
//! `witnessed`, else `peer`. M1 records no arrival event (backup restore
//! M3, peers M8, bundles M9), so only `ingested`, `witnessed` and the
//! `peer` fallback arise; [`Origin::Bundle`] is reserved for arrival.
//!
//! A writer reads `ingested` or `witnessed` only when a key of this
//! node's own certified its seat and that key's device seat holds the
//! seat's certificate record (PRV-16). A node's own keys are the device
//! keys whose log begins with their `minted` and that no node identity
//! change replaced: after a node identity change (REC-24) the replaced
//! key's writers read `peer`, and so do the new key's until a confirm
//! counted under PRV-16 names its inception, which no M1 command makes.

use std::collections::{BTreeMap, BTreeSet};

use key::certificate::{SeatCertificate, SeatKind};
use key::key_event::NodeIdentityChange;
use key::signing::PublicKey;
use record::digest::Digest;
use record::event::EventKind;
use record::id::{Address, Seq, WriterId};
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
    /// The seq of the last event of the device seat's log read for them.
    read: u64,
}

impl KeySet {
    /// The key set `store` holds for the node whose device key is
    /// `node_key`: that key alone, and only while its device seat begins
    /// with its `minted` and no node identity change replaced it. A
    /// device log of another node's, held in the store, is no key of
    /// this one's.
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    pub fn load(store: &Store, node_key: &PublicKey) -> Result<Self, StoreError> {
        let fingerprint = node_key.fingerprint();
        let mut device = None;
        let mut replaced = false;
        for seat in store.seats()? {
            let Some(cert) = SeatCertificate::from_value(&seat.certificate)
                .ok()
                .filter(|c| c.seat_kind == SeatKind::Device && c.check().is_ok())
            else {
                continue;
            };
            let first = store.event(Address::new(seat.writer, Seq::FIRST))?;
            if cert.certifying_key == *node_key && begins_genesis(first.as_ref(), node_key) {
                device = Some(seat.writer);
            }
            replaced |= identity_change(first.as_ref())
                .is_some_and(|change| change.replaces == fingerprint);
        }
        let mut keys = Self {
            device: device.filter(|_| !replaced),
            records: BTreeMap::new(),
            read: 0,
        };
        if keys.device.is_some() {
            keys.records.insert(fingerprint, BTreeSet::new());
            keys.refresh(store)?;
        }

        Ok(keys)
    }

    /// Reads the certificate records the device seat gained since this
    /// set was loaded or last refreshed, a page of its log at a time, so
    /// a new run seat costs what was gained. A new device seat calls for
    /// [`load`](Self::load).
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    pub fn refresh(&mut self, store: &Store) -> Result<(), StoreError> {
        let Some(device) = self.device else {
            return Ok(());
        };
        loop {
            let events = store.events_after(device, self.read, 256)?;
            let Some(last) = events.last() else {
                return Ok(());
            };
            self.read = last.link.header.address.seq.get();
            for records in self.records.values_mut() {
                records.extend(certificate_records(&events));
            }
        }
    }

    /// The writer of the device seat of this node's key: the one whose
    /// principal acts this node's principal took. None when the key is
    /// not one of the node's own (REC-24).
    #[must_use]
    pub fn device_writer(&self) -> Option<WriterId> {
        self.device
    }

    /// Whether `seat` is one of a run this node recorded itself: a run
    /// seat whose writer is `witnessed`, or an ingest seat's that is
    /// `ingested` (PRV-13, REC-19); never a device seat's.
    #[must_use]
    pub fn is_own_run(&self, seat: &StoredSeat) -> bool {
        !is_device_seat(seat)
            && matches!(self.origin_of(seat), Origin::Witnessed | Origin::Ingested)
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
    key: Digest,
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
        let seat_of = |key| seats.iter().find(|s| s.key == key);
        let chain =
            std::iter::successors(seat_of(fingerprint), |seat| seat.replaces.and_then(seat_of));
        // Each step takes one seat, so a chain that loops ends too.
        for seat in chain.take(seats.len()) {
            let records = certificate_records(&store.log(seat.writer)?);
            if seat.key == fingerprint {
                found.current.device = Some(seat.writer);
                found.current.records.insert(seat.key, records);
            } else {
                found.replaced_devices.push(seat.writer);
                found.replaced.records.insert(seat.key, records);
            }
        }

        Ok(found)
    }

    /// The writer of the device seat of the node's device key.
    #[must_use]
    pub fn device_writer(&self) -> Option<WriterId> {
        self.current.device
    }

    /// The writers of the device seats of the replaced keys.
    #[must_use]
    pub fn replaced_key_device_writers(&self) -> &[WriterId] {
        &self.replaced_devices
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

/// The device seats in `store` whose logs hold their key's inception.
fn device_seats(store: &Store) -> Result<Vec<DeviceSeat>, StoreError> {
    let mut found = Vec::new();
    for seat in store.seats()? {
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
            key: cert.certifying_key.fingerprint(),
            replaces: identity_change(first.as_ref()).map(|c| c.replaces),
        });
    }

    Ok(found)
}

/// The node identity change event `event` holds, when it is one.
fn identity_change(event: Option<&Stored>) -> Option<NodeIdentityChange> {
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

/// The certificate records `log` holds: each one's certificate digest
/// and writer.
fn certificate_records(log: &[Stored]) -> BTreeSet<(String, String)> {
    log.iter()
        .filter(|s| s.link.header.kind == EventKind::CertificateRecord)
        .filter_map(|s| s.content.as_ref())
        .filter_map(|c| Some((c["certificate"].as_str()?, c["writer"].as_str()?)))
        .map(|(digest, writer)| (digest.to_owned(), writer.to_owned()))
        .collect()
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
