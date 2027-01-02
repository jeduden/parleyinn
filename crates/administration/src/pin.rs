//! Pins (PIN-01, PIN-03, PIN-04, PIN-06): verbatim text a principal's
//! act adds to a room. A pin is read from the `pin_add`, `pin_edit`,
//! `pin_unpin` and `verdict_unpin` acts of this node's
//! device seats alone, so nothing a harness skill, an agent or a
//! repository's configuration writes is ever one (I2). The pins, and
//! which of them qualify by which version ([`qualifying()`]), are a
//! function of principal acts alone (I10).

mod qualifying;

use std::collections::BTreeSet;

use key::certificate::SeatCertificate;
use record::event::EventKind;
use record::id::{Address, RoomId, Seq, WriterId};
use serde_json::Value;
use store::{Store, StoredSeat};

use crate::AdminError;
use crate::act::{self, Recorded};
use crate::node::{Node, ThisNode};
use crate::origin::DeviceKeys;
use crate::purge::kept::KeptActs;
use crate::quarantine;

pub(crate) use qualifying::qualifying_in_copy;
pub use qualifying::{
    PinWriters, QualifyingPins, qualifying, qualifying_in, removed_from_restore_block,
    seen_elsewhere, unreadable_quarantine_acts,
};

/// The act's name in the record.
pub const ADD: &str = "pin_add";
/// The name of the act that adds a pin version.
pub const EDIT: &str = "pin_edit";
/// The name of the act that unpins a pin.
pub const UNPIN: &str = "pin_unpin";
/// The name of the act that unpins a verdict, neutral where unpinning
/// another pin is widening (OWN-11).
pub const UNPIN_VERDICT: &str = "verdict_unpin";

/// Every pin type (PIN-03).
pub const TYPES: [&str; 8] = [
    "constraint",
    "preference",
    "decision",
    "fact",
    "episode",
    "intent",
    "verdict",
    "stake",
];

/// Whether a pin of `pin_type` restores: only `constraint`, `preference`
/// and `intent` do (PIN-06).
#[must_use]
pub fn restores(pin_type: &str) -> bool {
    matches!(pin_type, "constraint" | "preference" | "intent")
}

/// Whether `pin_type` is a pin type.
#[must_use]
pub fn is_type(pin_type: &str) -> bool {
    TYPES.contains(&pin_type)
}

/// The pin type of an intent, a room's lead pin (LANE-20).
pub const INTENT: &str = "intent";

/// The intent on `room`'s pin list, if the room has one; it has at most
/// one (LANE-35).
#[must_use]
pub fn intent_of<'a>(pins: &'a [Pin], room: &str) -> Option<&'a Pin> {
    pins.iter().find(|p| p.pin_type == INTENT && p.room == room)
}

/// The most characters a pin's text holds (PIN-03; frozen in M2 with its
/// evidence).
pub const MAX_CHARS: usize = 1_000;

/// The delimiter sequences of the restore block (INJ-08, §9.4): no pin
/// text holds one, so none can close the block early or open another.
pub const DELIMITERS: [&str; 2] = ["<parinn-restore", "</parinn-restore"];

/// Why a pin's text is refused (PIN-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRefusal {
    /// More than [`MAX_CHARS`] characters.
    TooLong,
    /// Holds a restore block delimiter sequence.
    Delimiter,
}

impl TextRefusal {
    /// What an audit entry says.
    #[must_use]
    pub fn detail(self) -> &'static str {
        match self {
            Self::TooLong => "pin text too long",
            Self::Delimiter => "pin text holds a restore block delimiter",
        }
    }
}

/// Checks a pin's text against PIN-03's bounds.
///
/// # Errors
///
/// Fails when the text is over [`MAX_CHARS`] characters or holds a
/// delimiter sequence of the restore block.
pub fn check_text(text: &str) -> Result<(), TextRefusal> {
    if text.chars().count() > MAX_CHARS {
        Err(TextRefusal::TooLong)
    } else if DELIMITERS.iter().any(|d| text.contains(d)) {
        Err(TextRefusal::Delimiter)
    } else {
        Ok(())
    }
}

/// A pin candidate as the record holds it: text an agent proposed, with
/// the address of the event that holds it. Never a pin, and with no pin
/// author: it is untrusted (PIN-02).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub address: Address,
    pub pin_type: String,
    pub text: String,
    /// The name of the run that proposed it; none when no run was served.
    pub run: Option<String>,
}

/// The pin candidates in `device`, the writer of this node's device seat
/// in its personal room, in seq order.
///
/// # Errors
///
/// Fails when the store does.
pub fn candidates(store: &Store, device: WriterId) -> Result<Vec<Candidate>, AdminError> {
    let log = store.log(device)?;

    Ok(log
        .into_iter()
        .filter(|s| s.link.header.kind == EventKind::PinCandidate)
        .filter_map(|s| {
            let content = s.content?;
            Some(Candidate {
                address: s.link.header.address,
                pin_type: content.get("pin_type")?.as_str()?.to_owned(),
                text: content.get("text")?.as_str()?.to_owned(),
                run: content
                    .get("run")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
        .collect())
}

/// A pin version: the text an act gave its pin, verbatim, and the seq of
/// that act in the writer of the pin's acts. No act changes one (PIN-04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub seq: Seq,
    pub text: String,
}

/// A pin as the record holds it: the act that added it, its room, its
/// pin type, its pin priority, the version it stands at and every earlier
/// one, each verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// The writer of the act that added it: with `seq`, its id.
    pub writer: WriterId,
    pub seq: Seq,
    /// The seq of the act that holds the text of the version it stands at:
    /// its newest, or, in a pin [`qualifying()`] returns, the one it
    /// restores by.
    pub current: Seq,
    pub room: String,
    pub pin_type: String,
    pub priority: u64,
    /// The text of the version it stands at.
    pub text: String,
    /// The versions before that one, version 1 first.
    pub earlier: Vec<Version>,
}

impl Pin {
    /// The text of each of its versions up to the one it stands at,
    /// version 1 first.
    pub fn versions(&self) -> impl Iterator<Item = &str> {
        let earlier = self.earlier.iter().map(|v| v.text.as_str());

        earlier.chain(std::iter::once(self.text.as_str()))
    }

    /// The seq of the act of each of its versions up to the one it stands
    /// at, version 1 first.
    pub fn seqs(&self) -> impl DoubleEndedIterator<Item = Seq> {
        let earlier = self.earlier.iter().map(|v| v.seq);

        earlier.chain(std::iter::once(self.current))
    }

    /// The number of the version it stands at.
    #[must_use]
    pub fn version(&self) -> usize {
        self.earlier.len() + 1
    }
}

/// A pin the principal's configuration declares under one slot (PIN-01,
/// ADM-04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    pub slot: String,
    pub pin_type: String,
    pub priority: u64,
    pub text: String,
}

/// The configuration pins `settings`, the settings a configuration
/// acceptance recorded, declare, in slot order. A slot with no text is
/// none; its pin type defaults to `constraint` and its pin priority to 1,
/// as `parinn pin add` defaults them.
#[must_use]
pub fn declared(settings: &serde_json::Value) -> Vec<Declared> {
    let Some(map) = settings.as_object() else {
        return Vec::new();
    };
    let slots: BTreeSet<&str> = map
        .keys()
        .filter_map(|k| k.strip_prefix("configuration_pin.")?.split('.').next())
        .collect();

    slots
        .into_iter()
        .filter_map(|slot| {
            let get = |setting: &str| map.get(&format!("configuration_pin.{slot}.{setting}"));
            Some(Declared {
                slot: slot.to_owned(),
                text: get("text")?.as_str()?.to_owned(),
                pin_type: get("type")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("constraint")
                    .to_owned(),
                priority: get("priority")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(1),
            })
        })
        .collect()
}

/// The principal acts of each of this node's device seats, each writer's
/// in seq order, the personal room's first: a pin's acts are in the
/// writer of this node's device seat in the pin's room.
///
/// # Errors
///
/// Fails when the store does.
pub fn acts(store: &Store, node: &Node) -> Result<Vec<Recorded>, AdminError> {
    acts_where(store, node.this(), node.device_writer(), |_| true)
}

/// Of [`acts`], those of this node's device seats in `rooms`.
///
/// # Errors
///
/// Fails when the store does.
pub fn acts_of(
    store: &Store,
    node: &Node,
    rooms: &BTreeSet<RoomId>,
) -> Result<Vec<Recorded>, AdminError> {
    // With no room there is no seat to look for.
    if rooms.is_empty() {
        return Ok(Vec::new());
    }

    let wanted = |room| rooms.contains(&room);

    acts_where(store, node.this(), node.device_writer(), wanted)
}

/// [`acts`], as `copy`, a backup's store, holds them of the node whose
/// device seat in its personal room `seat` is.
fn acts_in_copy(copy: &Store, seat: &StoredSeat) -> Result<Vec<Recorded>, AdminError> {
    let node = ThisNode {
        device_key: SeatCertificate::from_value(&seat.certificate)?.certifying_key,
        personal_room: seat.room,
    };

    acts_where(copy, node, seat.writer, |_| true)
}

/// Of the principal acts of the device seats of `node`, whose writer in
/// its personal room is `own`, those in each room `wanted` takes.
fn acts_where(
    store: &Store,
    node: ThisNode,
    own: WriterId,
    wanted: impl Fn(RoomId) -> bool,
) -> Result<Vec<Recorded>, AdminError> {
    // A purge records its tombstones in this node's device seat in its
    // personal room, whatever room it purges.
    let devices = quarantine::device_writers(store, node.personal_room)?;
    let kept = KeptActs::read(store, &devices)?;
    let mut found = Vec::new();
    for (room, writer) in node.device_seats(store, own)? {
        if wanted(room) {
            found.extend(act::acts_in(store, &kept, writer)?);
        }
    }

    Ok(found)
}

/// How many pins were written from the device seats that each device key a
/// node identity change replaced on this node certified, in whichever room.
/// This node's device key certified none of those seats, so the pins do not
/// restore on this node (REC-24, PIN-10).
///
/// # Errors
///
/// Fails when the store does.
pub fn under_replaced_keys(store: &Store, node: &Node) -> Result<usize, AdminError> {
    let keys = DeviceKeys::load(store, &node.device().public())?;
    let own = keys.device_writer();
    let replaced = keys.device_writers().filter(|w| Some(*w) != own);
    let personal: Vec<WriterId> = replaced.collect();
    if personal.is_empty() {
        return Ok(0);
    }
    let devices = quarantine::device_writers(store, node.personal_room())?;
    let kept = KeptActs::read(store, &devices)?;
    let mut found = 0;
    for seat in store.device_seats()? {
        if personal.contains(&seat.writer) || keys.certified_by_replaced_key(&seat) {
            found += pins(&act::acts_in(store, &kept, seat.writer)?).len();
        }
    }

    Ok(found)
}

/// The pins the acts `acts`, each writer's in seq order, add and do not
/// unpin, each at the version its last edit made. A pin is named by the
/// address of its adding act, so writers' seqs never mix. An act that
/// does not read as a pin, an edit or an unpin is none, and so is one
/// naming a pin that is not there. An edit or unpin counts only in the
/// pin's own writer, so one room's device seat never edits or unpins
/// another room's pin; an unpin act names only a pin of its own kind,
/// `verdict_unpin` a verdict and `pin_unpin` any other (OWN-11). A
/// room's intent is before its other pins (LANE-20).
#[must_use]
pub fn pins(acts: &[Recorded]) -> Vec<Pin> {
    let mut pins: Vec<Pin> = Vec::new();
    for act in acts {
        change(&mut pins, act);
    }
    intents_first(&mut pins);

    pins
}

/// Changes `pins` as `act` changes the pin list.
fn change(pins: &mut Vec<Pin>, act: &Recorded) {
    match act.name.as_str() {
        ADD => add(pins, act),
        EDIT => edit(pins, act),
        UNPIN => unpin(pins, act, false),
        UNPIN_VERDICT => unpin(pins, act, true),
        _ => {}
    }
}

/// Puts each room's intent before the other pins, which keep their order
/// (LANE-20).
fn intents_first(pins: &mut [Pin]) {
    pins.sort_by_key(|p| p.pin_type != INTENT);
}

/// Whether, of the pins the acts `acts` added, unpinned since or not,
/// the most recently added one that had a version with `text` has the pin
/// type `pin_type` and pin priority `priority`.
#[must_use]
pub fn last_pinned_as(acts: &[Recorded], text: &str, pin_type: &str, priority: u64) -> bool {
    let mut added: Vec<Pin> = Vec::new();
    for act in acts {
        match act.name.as_str() {
            ADD => added.extend(read(act)),
            EDIT => edit(&mut added, act),
            _ => {}
        }
    }

    added
        .iter()
        .rev()
        .find(|p| p.versions().any(|v| v == text))
        .is_some_and(|p| p.pin_type == pin_type && p.priority == priority)
}

/// The address of the pin an edit or unpin names; none when that pin is
/// not in the act's own writer.
fn named(act: &Recorded) -> Option<Address> {
    let text = act.content.get("pin")?.as_str()?;
    let (address, _) = Address::parse(text).ok()?;

    (address.writer == act.writer).then_some(address)
}

/// Whether `pin` is the one the act at `address` made.
fn at(pin: &Pin, address: Address) -> bool {
    (pin.writer, pin.seq) == (address.writer, address.seq)
}

/// Takes off the pin `act` names, if it is a verdict exactly when
/// `verdict` is.
fn unpin(pins: &mut Vec<Pin>, act: &Recorded, verdict: bool) {
    let Some(address) = named(act) else {
        return;
    };
    pins.retain(|p| !at(p, address) || (p.pin_type == "verdict") != verdict);
}

/// Adds the version `act` holds to the pin it names.
fn edit(pins: &mut [Pin], act: &Recorded) {
    let Some(address) = named(act) else {
        return;
    };
    let text = act.content.get("text").and_then(Value::as_str);
    if let (Some(pin), Some(text)) = (pins.iter_mut().find(|p| at(p, address)), text) {
        pin.earlier.push(Version {
            seq: std::mem::replace(&mut pin.current, act.seq),
            text: std::mem::replace(&mut pin.text, text.to_owned()),
        });
    }
}

/// The pin of `pins` that `address` names.
#[must_use]
pub fn find(pins: &[Pin], address: Address) -> Option<&Pin> {
    pins.iter().find(|p| at(p, address))
}

fn read(act: &Recorded) -> Option<Pin> {
    let field = |name: &str| act.content.get(name).and_then(Value::as_str);

    Some(Pin {
        writer: act.writer,
        seq: act.seq,
        current: act.seq,
        room: field("room")?.to_owned(),
        pin_type: field("pin_type")?.to_owned(),
        priority: act.content.get("priority")?.as_u64()?,
        text: field("text")?.to_owned(),
        earlier: Vec::new(),
    })
}

/// Adds the pin `act` holds. A second intent for a room whose pin list
/// holds one is void: the room keeps the one it has (LANE-35).
fn add(pins: &mut Vec<Pin>, act: &Recorded) {
    let added = read(act);
    pins.extend(added.filter(|p| p.pin_type != INTENT || intent_of(pins, &p.room).is_none()));
}

#[cfg(test)]
mod tests;
