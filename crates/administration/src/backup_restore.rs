//! A backup restore (ADM-06): what of a copy this node reinstates as
//! received events, what it refuses, and what it records.

mod carry_out;
mod causes;
mod per_writer;
mod refusal;

use std::collections::{BTreeMap, BTreeSet};

use record::chain::Link;
use record::digest::RecordDigest;
use record::id::{Address, RoomId, WriterId};
use store::{Reinstate, Reinstated, Store, StoredSeat};

pub use carry_out::{Done, NotCarriedOut, Stopped, carry_out};
pub use refusal::Refusal;

use crate::node::Node;
use crate::pin::{self, Pin};
use crate::quarantine::{device_writers, node_identity_change};
use crate::refused_segment::RefusedSegment;
use crate::verify::{Report, VerifyError, verify};
use crate::{AdminError, origin};

/// What a backup restore does with a copy, before it does any of it: what
/// the principal confirms.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// The seats this node lacks and the ranges of events after its newest
    /// of each writer.
    pub reinstated: Reinstated,
    /// The digest of the chained headers of each range of `reinstated`, in
    /// their order, as the copy held it when this was planned: what binds
    /// the plan to that copy.
    pub headers: Vec<RecordDigest>,
    /// How many events the ranges of `reinstated` hold.
    pub events: u64,
    /// The rooms those events lie in, by which a person recalls them, as
    /// none is this node's personal room (VIEW-09).
    pub rooms: BTreeSet<RoomId>,
    /// How many events of the copy this node holds already.
    pub already_held: u64,
    /// The first refused segment of each writer that is refused.
    pub refused_segments: Vec<RefusedSegment>,
    /// The copy's links of the writers refused for a second event at one
    /// seq, for the store to record what differs (PEER-10).
    pub offered: Vec<Link>,
    /// The pins of the copy that qualify on their own node and will not
    /// restore here, those in a refused segment included: a node restores
    /// the pins of its own device seats alone, by a version no quarantine
    /// excludes (PIN-10, SEC-12).
    pub pins_not_restoring: Vec<PinOfCopy>,
}

/// A pin of the copy, to name to the principal alone. It is no [`Pin`] of
/// this node, even where one it holds has the same id, and gives none, so
/// it goes in nothing built from pins for an agent (I2). Its pin type and
/// text are the copy's raw words, which it gives only through what makes
/// them safe where they are shown (SEC-06).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinOfCopy(Pin);

impl From<Pin> for PinOfCopy {
    fn from(pin: Pin) -> Self {
        Self(pin)
    }
}

impl PinOfCopy {
    /// The pin's id: the address of the act that added it.
    #[must_use]
    pub fn address(&self) -> Address {
        Address::new(self.0.writer, self.0.seq)
    }

    /// The number of the version it stood at in the copy.
    #[must_use]
    pub fn version(&self) -> usize {
        self.0.version()
    }

    #[must_use]
    pub fn priority(&self) -> u64 {
        self.0.priority
    }

    /// Its pin type and its text, each as `safe` makes it.
    #[must_use]
    pub fn words(&self, safe: impl Fn(&str) -> String) -> [String; 2] {
        [&self.0.pin_type, &self.0.text].map(|words| safe(words))
    }
}

impl Plan {
    /// Each range of `reinstated` as `<writer>:<first>-<last>`, as the
    /// principal act and the report name it.
    #[must_use]
    pub fn ranges(&self) -> Vec<String> {
        let ranges = self.reinstated.ranges.iter();

        ranges.map(named).collect()
    }

    /// Whether this node lacks nothing that the copy would bring: there is
    /// then nothing to confirm, and no act to take.
    #[must_use]
    pub fn reinstates_nothing(&self) -> bool {
        self.reinstated.seats.is_empty() && self.reinstated.ranges.is_empty()
    }
}

/// `range` as `<writer>:<first>-<last>`.
fn named(range: &Reinstate) -> String {
    format!("{}:{}-{}", range.writer, range.first, range.last)
}

/// The outcome of planning a backup restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Planned {
    Ready(Box<Plan>),
    /// It is refused whole: nothing of the copy is reinstated and nothing
    /// is recorded. The caller audits and counts each of these (I6).
    Refused {
        /// Every cause that refuses it.
        causes: Vec<Refusal>,
        /// The first refused segment of each writer that is refused, as in
        /// [`Plan`].
        refused_segments: Vec<RefusedSegment>,
        /// The copy's links of the writers refused for a second event at
        /// one seq, as in [`Plan`]: to name what differs, not to record it.
        offered: Vec<Link>,
    },
}

/// Plans the backup restore of `copy`, which [`verify_copy`] passed, into
/// `store`, the store of `node`. It writes nothing.
///
/// # Errors
///
/// Fails when either store does, or when the copy holds a writer with no
/// seat or an event in no segment, which no copy that passed does.
pub fn plan(store: &Store, node: &Node, copy: &Store) -> Result<Planned, AdminError> {
    let sorted = per_writer::sort(store, node, copy)?;
    let mut causes = sorted.refusals;
    causes.extend(causes::find(store, node, copy, &sorted.plan.reinstated)?);
    if !causes.is_empty() {
        return Ok(Planned::Refused {
            causes,
            refused_segments: sorted.plan.refused_segments,
            offered: sorted.plan.offered,
        });
    }

    let pins_not_restoring = pins_not_restoring(store, node, copy)?;

    Ok(Planned::Ready(Box::new(Plan {
        pins_not_restoring,
        ..sorted.plan
    })))
}

/// The pins in `copy` that qualify on their own node and that do not
/// restore here, version and text: a pin that restores here by an older
/// version alone does not restore as the copy has it.
fn pins_not_restoring(
    store: &Store,
    node: &Node,
    copy: &Store,
) -> Result<Vec<PinOfCopy>, AdminError> {
    let here = pin::qualifying(store, node, &pin::acts(store, node)?)?;
    let restoring: BTreeMap<_, _> = here.iter().map(|p| ((p.writer, p.seq), p)).collect();
    let restores = |of_copy: &Pin| {
        let here = restoring.get(&(of_copy.writer, of_copy.seq));

        here.is_some_and(|p| p.versions().nth(of_copy.version() - 1) == Some(&of_copy.text))
    };
    let mut found = Vec::new();
    for seat in current_device_seats(copy)? {
        let mut pins = pin::qualifying_in_copy(copy, &seat)?;
        pins.retain(|p| !restores(p));
        found.extend(pins.into_iter().map(PinOfCopy::from));
    }

    Ok(found)
}

/// The device seats in `copy` that lie in their node's personal room and
/// that no other one of it replaced: each is its node's own when the copy
/// was taken, and a node restores the pins of that one, and of those its
/// key certified in the rooms its principal created, alone (PIN-10).
/// One said to be replaced from another room is not (REC-24).
fn current_device_seats(copy: &Store) -> Result<Vec<StoredSeat>, AdminError> {
    let mut seats = origin::personal_device_seats(copy)?;
    let mut replaced = BTreeSet::new();
    for seat in &seats {
        let first = node_identity_change(copy, seat.writer)?;
        let change = origin::identity_change(first.as_ref());
        replaced.extend(change.map(|c| (seat.room, c.chain_head.address.writer)));
    }
    seats.retain(|seat| !replaced.contains(&(seat.room, seat.writer)));

    Ok(seats)
}

/// The writers of each node's device seats in `copy` that lie in its
/// personal room, whose logs hold its quarantines and tombstones.
fn nodes(copy: &Store) -> Result<Vec<Vec<WriterId>>, AdminError> {
    let seats = origin::personal_device_seats(copy)?;
    let rooms: BTreeSet<_> = seats.iter().map(|s| s.room).collect();

    rooms
        .into_iter()
        .map(|room| device_writers(copy, room))
        .collect()
}

/// Checks `copy`, a backup's store, before anything else of it is read
/// (ADM-06): that it holds no schema object this parinn does not ship,
/// then its whole record against the device key of the node it was taken
/// of. That node is one whose device seat holds its device key's
/// inception; a copy holds a device seat of another node too once its
/// node reinstated a backup itself, so each one's key is tried, and the
/// copy passes with the first that verifies it.
///
/// # Errors
///
/// Fails with the first failure under the first key, which may name
/// schema objects in the copy's raw words, or as a missing
/// genesis when no device seat holds an inception.
pub fn verify_copy(copy: &Store) -> Result<Report, VerifyError> {
    let objects = copy.foreign_schema_objects()?;
    if !objects.is_empty() {
        return Err(VerifyError::Unshipped { objects });
    }
    let mut first = None;
    for key in origin::device_keys(copy)? {
        match verify(copy, &key) {
            Ok(report) => return Ok(report),
            Err(e) => first = first.or(Some(e)),
        }
    }

    Err(first.unwrap_or(VerifyError::Genesis(
        "no device seat of the copy holds the inception of the device key that certified it",
    )))
}

#[cfg(test)]
mod tests;
