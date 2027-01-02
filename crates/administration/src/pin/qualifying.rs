//! Which pins qualify, and by which version (PIN-06, PIN-10): each pin
//! of a type that restores, by its newest version no quarantine excludes.
//! What a quarantine excludes from a restore block depends on its class
//! (SEC-12):
//!
//! - A widening one excludes each version its selector matches, those
//!   recorded after it included.
//! - A cut one excludes the versions its selector matched when it was
//!   recorded, but for the one each pin restored by. So no cut act removes
//!   a version that restores, whatever it names and whatever another
//!   process recorded meanwhile (OWN-11).
//!
//! One whose selector does not read excludes each version where it is
//! widening, as no one can tell what it was to exclude (I5), until a release
//! names the address of its act, and none where it is a cut one, which removes
//! no version that restores.
//!
//! A release takes back every quarantine of its selector. No quarantine
//! changes the pin list, which is room state (SEC-12): a room keeps an
//! intent whose versions are all quarantined, so it takes no second one
//! (LANE-35).
//!
//! What qualifies is a function of principal acts alone (I10): those of
//! this node's device seats, each of which holds the pins of its room. The
//! quarantines and their releases lie in the personal room's, after those
//! of each device seat a node identity change replaced, which stay in
//! force. A cut quarantine names what it had seen in each other room,
//! which tells the versions recorded after it.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;

use record::id::{Address, RoomId, Seq, WriterId};
use serde_json::Value;
use store::{Store, StoredSeat};

use super::{Pin, Version, acts_in_copy, acts_where, pins, restores};
use crate::AdminError;
use crate::act::{Class, Recorded, acts_in};
use crate::node::{Node, ThisNode};
use crate::purge::kept::KeptActs;
use crate::quarantine::{self, Selector, WriterFacts};

/// Qualifying pins (PIN-06, PIN-10), what a restore block takes its pins
/// from (INJ-03). They read as a slice of pins and cannot change. Only
/// [`qualifying()`] makes one that holds a pin, so no pin list stands in
/// for them; the default holds none.
///
/// ```compile_fail,E0423
/// use administration::pin::QualifyingPins;
///
/// let made = QualifyingPins(Vec::new());
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QualifyingPins(Vec<Pin>);

impl Deref for QualifyingPins {
    type Target = [Pin];

    fn deref(&self) -> &[Pin] {
        &self.0
    }
}

/// The pins that qualify among those `acts` leave, in the pin list's
/// order, each as it stood at the version it restores by; its `earlier`
/// ones may be quarantined. `acts` are the principal acts of `node`'s
/// device seat in its personal room, which hold its quarantines, and of
/// its device seats in whichever other rooms the pins are wanted of
/// ([`pin::acts_of`](crate::pin::acts_of)).
///
/// # Errors
///
/// Fails when the store does.
pub fn qualifying(
    store: &Store,
    node: &Node,
    acts: &[Recorded],
) -> Result<QualifyingPins, AdminError> {
    let (own, personal) = (node.device_writer(), node.personal_room());

    Ok(QualifyingPins(qualified(store, own, personal, acts)?))
}

/// The pins that qualify in the personal room of `node` and in `rooms`, as
/// [`qualifying()`] gives them, for what reads its record with no key of
/// it. `own` is the writer of its device seat in its personal room. They
/// are no [`QualifyingPins`]: they answer a recall, and go in no restore
/// block (I2).
///
/// # Errors
///
/// Fails when the store does.
pub fn qualifying_in(
    store: &Store,
    node: ThisNode,
    own: WriterId,
    rooms: &BTreeSet<RoomId>,
) -> Result<Vec<Pin>, AdminError> {
    let wanted = |room| room == node.personal_room || rooms.contains(&room);
    let acts = acts_where(store, node, own, wanted)?;

    qualified(store, own, node.personal_room, &acts)
}

/// The pins that qualify among those `acts` leave, where `own` is the
/// writer of the node's device seat in `personal`, its personal room.
fn qualified(
    store: &Store,
    own: WriterId,
    personal: RoomId,
    acts: &[Recorded],
) -> Result<Vec<Pin>, AdminError> {
    let before = replaced_seats_acts(store, own, personal)?;
    let of_own = acts.iter().filter(|a| a.writer == own);

    Ok(by_acts(
        before.iter().chain(of_own),
        pins(acts),
        &PinWriters::of(store, acts)?,
    ))
}

/// How many quarantines, or releases of one, among `acts` and those of the
/// device seats a node identity change replaced do not read whole: by
/// their selector or by what they name as seen. [`qualifying()`] lets such
/// a one exclude no less than it was to, but for a cut one without a
/// selector, so a caller that restores counts them (I6).
///
/// # Errors
///
/// Fails when the store does.
pub fn unreadable_quarantine_acts(
    store: &Store,
    node: &Node,
    acts: &[Recorded],
) -> Result<usize, AdminError> {
    let before = replaced_seats_acts(store, node.device_writer(), node.personal_room())?;
    let own = acts.iter().filter(|a| a.writer == node.device_writer());

    Ok(before.iter().chain(own).filter(|a| !reads_whole(a)).count())
}

/// The pins in `copy`, a backup's store, that qualify on the node whose
/// device seat in its personal room `seat` is, in each of its rooms, each
/// as [`qualifying()`] gives it. They are no [`QualifyingPins`]: another
/// node's pins, or this node's of another time, go in no restore block
/// here (I2).
///
/// # Errors
///
/// Fails when the store does.
pub(crate) fn qualifying_in_copy(copy: &Store, seat: &StoredSeat) -> Result<Vec<Pin>, AdminError> {
    qualified(copy, seat.writer, seat.room, &acts_in_copy(copy, seat)?)
}

/// What `act`, a quarantine, names as seen in other rooms; none when it
/// names what does not read, or is a cut one that names nothing at all.
fn named_as_seen(act: &Recorded) -> Option<Vec<Address>> {
    let Some(named) = act.content.get(quarantine::SEEN) else {
        return (act.class != Class::Cut).then(Vec::new);
    };
    let address = |a: &Value| Some(Address::parse(a.as_str()?).ok()?.0);

    named.as_array()?.iter().map(address).collect()
}

/// Whether the quarantine `act` had seen the event of `writer` at `seq`:
/// one before it in the writer that holds it, and up to the one it names
/// in another. Where what it names does not read, it counts as having seen
/// each, so that it excludes no less than it was to (I5).
fn had_seen(act: &Recorded, writer: WriterId, seq: Seq) -> bool {
    if writer == act.writer {
        return seq <= act.seq;
    }

    named_as_seen(act).is_none_or(|seen| {
        let mut last = seen.iter().filter(|a| a.writer == writer);
        last.any(|a| seq <= a.seq)
    })
}

/// Whether `act` is no quarantine, nor a release of one, or reads whole.
fn reads_whole(act: &Recorded) -> bool {
    if ![quarantine::ADD, quarantine::RELEASE].contains(&act.name.as_str()) {
        return true;
    }
    let selector = act.content.get("selector").and_then(Selector::from_value);

    selector.is_some() && named_as_seen(act).is_some()
}

/// What a selector reads of each writer that holds pins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PinWriters(BTreeMap<WriterId, WriterFacts>);

impl PinWriters {
    /// The writers of `acts`, each of a device seat, which records no run.
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    pub fn of(store: &Store, acts: &[Recorded]) -> Result<Self, AdminError> {
        let mut facts = BTreeMap::new();
        for writer in acts.iter().map(|a| a.writer).collect::<BTreeSet<_>>() {
            let seat = store.seat(writer)?;
            facts.extend(seat.map(|s| (writer, WriterFacts::of_seat(&s, None))));
        }

        Ok(Self(facts))
    }

    /// Whether `selector` matches the version of `pin` whose act is at
    /// `version`: any does, for a writer that is none of these, so a
    /// version no one can place never escapes a quarantine.
    #[must_use]
    pub fn matches(&self, selector: &Selector, pin: &Pin, version: Seq) -> bool {
        self.0
            .get(&pin.writer)
            .is_none_or(|writer| selector.matches_act(writer, version))
    }
}

/// The pins of `qualifying` that restore by a version `selector` matches:
/// a quarantine of it removes those versions from a restore block, so it
/// is a widening act, and one that removes none a cut act (SEC-12). A pin
/// of a room no run has joined counts too, as it restores to the next one
/// that does (PIN-10).
#[must_use]
pub fn removed_from_restore_block<'a>(
    qualifying: &'a [Pin],
    selector: &Selector,
    writers: &PinWriters,
) -> Vec<&'a Pin> {
    qualifying
        .iter()
        .filter(|p| writers.matches(selector, p, p.current))
        .collect()
}

/// For each writer but `own`, the one the quarantine goes in, that holds
/// a pin of `listed` with a version `selector` matches: the newest version
/// of those pins, matched or not. A cut quarantine names these as seen.
#[must_use]
pub fn seen_elsewhere(
    listed: &[Pin],
    selector: &Selector,
    writers: &PinWriters,
    own: WriterId,
) -> Vec<Address> {
    let mut last: BTreeMap<WriterId, Seq> = BTreeMap::new();
    for pin in listed.iter().filter(|p| p.writer != own) {
        let matched = pin.seqs().any(|v| writers.matches(selector, pin, v));
        if matched {
            let seen = last.entry(pin.writer).or_insert(pin.current);
            *seen = (*seen).max(pin.current);
        }
    }

    last.into_iter().map(|(w, s)| Address::new(w, s)).collect()
}

/// The principal acts of each device seat that the one of `current`, in
/// the personal room `personal`, replaced. A node whose node identity never
/// changed has none, which the first event of `current` tells.
fn replaced_seats_acts(
    store: &Store,
    current: WriterId,
    personal: RoomId,
) -> Result<Vec<Recorded>, AdminError> {
    if quarantine::node_identity_change(store, current)?.is_none() {
        return Ok(Vec::new());
    }
    let devices = quarantine::device_writers(store, personal)?;
    let kept = KeptActs::read(store, &devices)?;
    let mut acts = Vec::new();
    for replaced in devices.iter().filter(|d| **d != current) {
        acts.extend(acts_in(store, &kept, *replaced)?);
    }

    Ok(acts)
}

/// A quarantine in force, as it bears on pin versions.
struct InForce {
    /// What a release names to take it back.
    selector: Selector,
    excluded: Excluded,
}

/// The versions a quarantine in force excludes.
enum Excluded {
    /// Each its selector matches: those of a widening one.
    Matched,
    /// Each there is: those of a widening one whose selector does not read.
    Every,
    /// These: those of a cut one.
    Only(BTreeSet<Address>),
}

impl InForce {
    /// Whether it excludes the version of `pin` whose act is at `version`.
    fn excludes(&self, writers: &PinWriters, pin: &Pin, version: Seq) -> bool {
        match &self.excluded {
            Excluded::Matched => writers.matches(&self.selector, pin, version),
            Excluded::Every => true,
            Excluded::Only(these) => these.contains(&Address::new(pin.writer, version)),
        }
    }
}

/// Those of `pins`, whose acts are in `writers`, that qualify under the
/// quarantines and releases `acts` hold, in the order they were recorded.
fn by_acts<'a>(
    acts: impl Iterator<Item = &'a Recorded>,
    pins: Vec<Pin>,
    writers: &PinWriters,
) -> Vec<Pin> {
    let mut in_force: Vec<InForce> = Vec::new();
    for act in acts {
        match act.name.as_str() {
            quarantine::ADD => {
                let at = Address::new(act.writer, act.seq);
                let added = quarantine::added(&act.content, at, act.class);
                let added = added.map(|(selector, reads)| {
                    let excluded = match (act.class, reads) {
                        (Class::Widening, true) => Excluded::Matched,
                        (Class::Widening, false) => Excluded::Every,
                        _ => {
                            let of = excluded_by_a_cut(&pins, act, &selector, &in_force, writers);
                            Excluded::Only(of)
                        }
                    };
                    InForce { selector, excluded }
                });
                in_force.extend(added);
            }
            quarantine::RELEASE => {
                let released = act.content.get("selector").and_then(Selector::from_value);
                in_force.retain(|q| Some(&q.selector) != released.as_ref());
            }
            _ => {}
        }
    }

    pins.into_iter()
        .filter(|p| restores(&p.pin_type))
        .filter_map(|p| restored(p, &in_force, writers))
        .collect()
}

/// The versions of `pins` that `act`, a cut quarantine of `selector`,
/// excludes, recorded while `in_force` are: of those it had seen, each it
/// matches but the one the pin restored by. One it had not seen counts as
/// recorded after it.
fn excluded_by_a_cut(
    pins: &[Pin],
    act: &Recorded,
    selector: &Selector,
    in_force: &[InForce],
    writers: &PinWriters,
) -> BTreeSet<Address> {
    let mut excluded = BTreeSet::new();
    for pin in pins {
        let seen = pin.seqs().filter(|v| had_seen(act, pin.writer, *v));
        let seen: Vec<Seq> = seen.collect();
        let spared = restoring(pin, seen.iter().copied(), in_force, writers);
        let matched = seen
            .into_iter()
            .filter(|v| Some(*v) != spared && writers.matches(selector, pin, *v));
        excluded.extend(matched.map(|v| Address::new(pin.writer, v)));
    }

    excluded
}

/// The version `pin` restores by of `versions`, oldest first: the newest
/// that none of `in_force` excludes; none when they exclude each.
fn restoring(
    pin: &Pin,
    versions: impl DoubleEndedIterator<Item = Seq>,
    in_force: &[InForce],
    writers: &PinWriters,
) -> Option<Seq> {
    versions
        .rev()
        .find(|version| !in_force.iter().any(|q| q.excludes(writers, pin, *version)))
}

/// `pin` as it stood at the version it restores by while `in_force` are,
/// if it restores.
fn restored(mut pin: Pin, in_force: &[InForce], writers: &PinWriters) -> Option<Pin> {
    let version = restoring(&pin, pin.seqs(), in_force, writers)?;
    let before = pin.earlier.iter().take_while(|v| v.seq != version).count();
    // None when it restores by the newest, which it stands at already.
    if let Some(Version { seq, text }) = pin.earlier.drain(before..).next() {
        (pin.current, pin.text) = (seq, text);
    }

    Some(pin)
}

#[cfg(test)]
mod tests;
