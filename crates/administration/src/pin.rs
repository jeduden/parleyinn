//! Pins (PIN-01, PIN-03, PIN-06): verbatim text a principal's act adds
//! to a room. A pin is read from the `pin_add` acts of this node's
//! device seat alone, so nothing a harness skill, an agent or a
//! repository's configuration writes is ever one (I2). The pins, and
//! which of them qualify, are a function of those acts (I10).

use record::event::EventKind;
use record::id::{Address, Seq, WriterId};
use serde_json::Value;
use store::Store;

use crate::AdminError;
use crate::act::Recorded;
use crate::node::Node;

/// The act's name in the record.
pub const ADD: &str = "pin_add";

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
}

/// The pin candidates in `node`'s device seat's writer, in seq order.
///
/// # Errors
///
/// Fails when the store does.
pub fn candidates(store: &Store, node: &Node) -> Result<Vec<Candidate>, AdminError> {
    let log = store.log(node.device_writer())?;

    Ok(log
        .into_iter()
        .filter(|s| s.link.header.kind == EventKind::PinCandidate)
        .filter_map(|s| {
            let content = s.content?;
            Some(Candidate {
                address: s.link.header.address,
                pin_type: content.get("pin_type")?.as_str()?.to_owned(),
                text: content.get("text")?.as_str()?.to_owned(),
            })
        })
        .collect())
}

/// A pin as the record holds it: the act that added it, its room, its
/// pin type, its pin priority and its text, verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// The writer of the act that added it: with `seq`, its id.
    pub writer: WriterId,
    pub seq: Seq,
    pub room: String,
    pub pin_type: String,
    pub priority: u64,
    pub text: String,
}

impl Pin {
    /// Whether it qualifies: a pin of a type that restores. The act
    /// that added it is its own trust (PIN-01).
    #[must_use]
    pub fn qualifies(&self) -> bool {
        restores(&self.pin_type)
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
    let slots: std::collections::BTreeSet<&str> = map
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

/// The pins the acts `acts` add, in seq order. An act that does not
/// read as a pin is none.
#[must_use]
pub fn pins(acts: &[Recorded]) -> Vec<Pin> {
    acts.iter()
        .filter(|a| a.name == ADD)
        .filter_map(read)
        .collect()
}

fn read(act: &Recorded) -> Option<Pin> {
    let field = |name: &str| act.content.get(name).and_then(Value::as_str);

    Some(Pin {
        writer: act.writer,
        seq: act.seq,
        room: field("room")?.to_owned(),
        pin_type: field("pin_type")?.to_owned(),
        priority: act.content.get("priority")?.as_u64()?,
        text: field("text")?.to_owned(),
    })
}

#[cfg(test)]
mod tests;
