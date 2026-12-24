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
//! A release takes back every quarantine of its selector. No quarantine
//! changes the pin list, which is room state (SEC-12): a room keeps an
//! intent whose versions are all quarantined, so it takes no second one
//! (LANE-35).
//!
//! What qualifies is a function of principal acts alone (I10): those of
//! this node's device seat in its personal room, which hold that room's
//! pins, and before them those of each device seat a node identity change
//! replaced, whose quarantines stay in force. No pin of a room the
//! principal created qualifies: no run has a seat in one yet (PIN-10).

use std::collections::BTreeSet;
use std::ops::Deref;

use record::id::Seq;
use store::{Store, StoredSeat};

use super::{Pin, Version, change, intents_first, restores};
use crate::AdminError;
use crate::act::{Class, Recorded, acts_in};
use crate::node::Node;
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

/// The pins of `node` that qualify, in the pin list's order, each as it
/// stood at the version it restores by; its `earlier` ones may be
/// quarantined. `acts` are the principal acts of `node`'s device seat in
/// its personal room ([`act::acts`](crate::act::acts)); of those of its
/// other device seats ([`pin::acts`](crate::pin::acts)), which may follow
/// them, no pin qualifies.
///
/// # Errors
///
/// Fails when the store does.
pub fn qualifying(
    store: &Store,
    node: &Node,
    acts: &[Recorded],
) -> Result<QualifyingPins, AdminError> {
    let writer = WriterFacts::of_device_seat(node);
    let before = replaced_seats_acts(store, &writer)?;

    Ok(QualifyingPins(by_acts(before.iter().chain(acts), &writer)))
}

/// The pins in `copy`, a backup's store, that qualify on the node whose
/// device seat `seat` is, each as [`qualifying()`] gives it. They are no
/// [`QualifyingPins`]: another node's pins, or this node's of another
/// time, go in no restore block here (I2).
///
/// # Errors
///
/// Fails when the store does.
pub(crate) fn qualifying_in_copy(copy: &Store, seat: &StoredSeat) -> Result<Vec<Pin>, AdminError> {
    let writer = WriterFacts::of_seat(seat, None);
    let before = replaced_seats_acts(copy, &writer)?;
    let devices = quarantine::device_writers(copy, seat.room)?;
    let own = acts_in(copy, &devices, seat.writer)?;

    Ok(by_acts(before.iter().chain(&own), &writer))
}

/// The pins of `qualifying`, whose acts are in `writer`, that restore by a
/// version `selector` matches: a quarantine of it removes those versions
/// from a restore block, so it is a widening act, and one that removes none
/// a cut act (SEC-12).
#[must_use]
pub fn removed_from_restore_block<'a>(
    qualifying: &'a [Pin],
    selector: &Selector,
    writer: &WriterFacts,
) -> Vec<&'a Pin> {
    qualifying
        .iter()
        .filter(|p| selector.matches_act(writer, p.current))
        .collect()
}

/// The principal acts of each device seat that the one `writer` is of
/// replaced. A node whose identity never changed has none, which the
/// first event of its device seat's writer tells.
fn replaced_seats_acts(store: &Store, writer: &WriterFacts) -> Result<Vec<Recorded>, AdminError> {
    let current = writer.writer;
    if quarantine::node_identity_change(store, current)?.is_none() {
        return Ok(Vec::new());
    }
    let devices = quarantine::device_writers(store, writer.room)?;
    let mut acts = Vec::new();
    for replaced in devices.iter().filter(|d| **d != current) {
        acts.extend(acts_in(store, &devices, *replaced)?);
    }

    Ok(acts)
}

/// A quarantine in force, as it bears on pin versions.
struct InForce {
    selector: Selector,
    /// The versions a cut one excludes; none for a widening one, which
    /// excludes each its selector matches.
    only: Option<BTreeSet<Seq>>,
}

impl InForce {
    /// Whether it excludes the version whose act is at `version` in
    /// `writer`.
    fn excludes(&self, writer: &WriterFacts, version: Seq) -> bool {
        self.only.as_ref().map_or_else(
            || self.selector.matches_act(writer, version),
            |only| only.contains(&version),
        )
    }
}

/// The pins that qualify by `acts`, in the order they were recorded. The
/// pins' acts are in `writer`; of another writer's, only the quarantines
/// and their releases count.
fn by_acts<'a>(acts: impl Iterator<Item = &'a Recorded>, writer: &WriterFacts) -> Vec<Pin> {
    let mut pins: Vec<Pin> = Vec::new();
    let mut in_force: Vec<InForce> = Vec::new();
    for act in acts {
        let selector = act.content.get("selector").and_then(Selector::from_value);
        match (act.name.as_str(), selector) {
            (quarantine::ADD, Some(selector)) => {
                let only = (act.class != Class::Widening)
                    .then(|| excluded_by_a_cut(&pins, &selector, &in_force, writer));
                in_force.push(InForce { selector, only });
            }
            (quarantine::RELEASE, Some(selector)) => in_force.retain(|q| q.selector != selector),
            _ if act.writer == writer.writer => change(&mut pins, act),
            _ => {}
        }
    }
    intents_first(&mut pins);

    pins.into_iter()
        .filter(|p| restores(&p.pin_type))
        .filter_map(|p| restored(p, &in_force, writer))
        .collect()
}

/// The versions of `pins` that a cut quarantine of `selector` excludes,
/// recorded while `in_force` are: each it matches but the one its pin
/// restores by.
fn excluded_by_a_cut(
    pins: &[Pin],
    selector: &Selector,
    in_force: &[InForce],
    writer: &WriterFacts,
) -> BTreeSet<Seq> {
    let matched = |version: &Seq| selector.matches_act(writer, *version);

    pins.iter()
        .filter(|p| p.seqs().any(|v| matched(&v)))
        .flat_map(|p| {
            let spared = restoring(p, in_force, writer);

            p.seqs().filter(matched).filter(move |v| Some(*v) != spared)
        })
        .collect()
}

/// The version `pin` restores by: its newest that none of `in_force`
/// excludes; none when they exclude each.
fn restoring(pin: &Pin, in_force: &[InForce], writer: &WriterFacts) -> Option<Seq> {
    pin.seqs()
        .rev()
        .find(|version| !in_force.iter().any(|q| q.excludes(writer, *version)))
}

/// `pin` as it stood at the version it restores by while `in_force` are,
/// if it restores.
fn restored(mut pin: Pin, in_force: &[InForce], writer: &WriterFacts) -> Option<Pin> {
    let version = restoring(&pin, in_force, writer)?;
    let before = pin.earlier.iter().take_while(|v| v.seq != version).count();
    // None when it restores by the newest, which it stands at already.
    if let Some(Version { seq, text }) = pin.earlier.drain(before..).next() {
        (pin.current, pin.text) = (seq, text);
    }

    Some(pin)
}

#[cfg(test)]
mod tests;
