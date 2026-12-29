//! What a tombstone keeps of a purged act, a principal act or a create
//! room act (ADM-07): its structural fields and provenance, never its
//! text. What derives from acts (quarantines, the risk acceptance, the
//! accepted configuration, a repository's bind, a room id) reads them
//! from the tombstone once the act is purged, so it derives as before
//! but for the purged content.
//!
//! The record keeps no recorder of an event yet, so there is none to
//! keep.

use std::collections::BTreeMap;

use record::event::{EventKind, Provenance};
use record::id::{Address, RoomId, Seq, WriterId};
use serde_json::{Map, Value, json};
use store::{Store, Stored};

use super::Tombstone;
use crate::AdminError;
use crate::quarantine;

/// The kinds of act a tombstone keeps the structural fields of.
pub const ACTS: [EventKind; 2] = [EventKind::PrincipalAct, EventKind::CreateRoom];

/// The fields of an act that are its structure. Every other field, such
/// as a reason, a pin's text or a room's title, is its text and goes
/// with it. Only a create room act holds a `nonce`, which its room id
/// derives from (LANE-35).
const STRUCTURAL: [&str; 24] = [
    "act",
    "class",
    "principal_surface",
    "audit_entry",
    "audit_hash",
    "digest",
    "settings",
    "risks",
    "repository",
    "repository_provisional",
    "replaces_provisional",
    "worktree_digest",
    "selector",
    "seen",
    "ranges",
    "scope",
    "path_digest",
    "room",
    "nonce",
    "pin_type",
    "priority",
    "personal_room_seat",
    "role",
    "covers",
];

/// Why the acts of a writer cannot be derived from.
const NOT_KEPT: &str = "a purged principal act has no tombstone that keeps what it did";

/// The act field that names a pin.
const PIN: &str = "pin";

/// The structural fields of the act `content` holds. An accepted
/// configuration keeps its settings but the text of each configuration
/// pin.
#[must_use]
pub fn structural(content: &Value) -> Value {
    let mut kept = Map::new();
    for (name, value) in content.as_object().into_iter().flatten() {
        if name != PIN && !STRUCTURAL.contains(&name.as_str()) {
            continue;
        }
        let value = match value.as_object() {
            Some(settings) if name == "settings" => Value::Object(
                settings
                    .iter()
                    .filter(|(k, _)| !is_pin_text(k))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            ),
            _ => value.clone(),
        };
        kept.insert(name.clone(), value);
    }

    Value::Object(kept)
}

/// Whether the act `content` holds has text: a field, or a setting, that
/// is not structural.
#[must_use]
pub fn holds_text(content: &Value) -> bool {
    structural(content) != *content
}

/// Whether `setting` is the text of a configuration pin.
fn is_pin_text(setting: &str) -> bool {
    setting.starts_with("configuration_pin.") && setting.ends_with(".text")
}

/// What a tombstone keeps of one purged act.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptAct {
    /// Where the act lay in the tombstone's writer range.
    pub seq: Seq,
    pub provenance: Provenance,
    /// Its structural fields.
    pub fields: Value,
}

impl KeptAct {
    /// The act as its tombstone holds it.
    #[must_use]
    pub fn to_value(&self) -> Value {
        json!({
            "seq": self.seq.get(),
            "provenance": self.provenance.name(),
            "fields": self.fields,
        })
    }

    /// The act `value` holds; none for content that is not one.
    #[must_use]
    pub fn from_value(value: &Value) -> Option<Self> {
        Some(Self {
            seq: Seq::new(value.get("seq")?.as_u64()?)?,
            provenance: Provenance::parse(value.get("provenance")?.as_str()?)?,
            fields: value.get("fields")?.clone(),
        })
    }
}

/// The structural fields of every purged act, by its address, that the
/// tombstones of some device seats keep. It is read once for all the
/// writers whose acts are then read, so their number never multiplies
/// the tombstones' (NFR-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptActs {
    devices: Vec<WriterId>,
    fields: BTreeMap<Address, Value>,
}

impl KeptActs {
    /// What the tombstones in the logs of `devices` keep.
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    pub fn read(store: &Store, devices: &[WriterId]) -> Result<Self, AdminError> {
        let mut out = BTreeMap::new();
        for device in devices {
            for (_, content) in store.contents(*device, EventKind::Tombstone)? {
                let Some(tombstone) = Tombstone::from_value(&content) else {
                    continue;
                };
                for act in tombstone.acts {
                    out.insert(Address::new(tombstone.writer, act.seq), act.fields);
                }
            }
        }

        Ok(Self {
            devices: devices.to_vec(),
            fields: out,
        })
    }

    /// The content of each principal act of `writer`, in seq order, a
    /// purged one holding what is kept of it, and no create room act. A
    /// purged act's kind, which its chained header still holds, tells the
    /// two apart, whatever a tombstone keeps of it. One read of the
    /// writer's log gives the acts and the kinds, however many acts were
    /// purged (NFR-01).
    ///
    /// # Errors
    ///
    /// Fails when the store does, and when no tombstone keeps anything of
    /// a purged act: it may be a quarantine, so nothing is derived without
    /// it (I5, I6).
    pub fn acts(&self, store: &Store, writer: WriterId) -> Result<Vec<(Seq, Value)>, AdminError> {
        let acts = store.contents_and_erased(writer, EventKind::PrincipalAct)?;

        self.filled(store, writer, acts)
    }

    /// [`Self::acts`] of those the log itself holds whole
    /// ([`Store::contents_in_log`]), for what derives only from acts that
    /// short: another act's content lost from the payload store (REC-09)
    /// fails no read of theirs. A purged act's fields read wherever its
    /// tombstone's content lies.
    ///
    /// # Errors
    ///
    /// As [`Self::acts`], but for the lost content of a longer act.
    pub fn acts_in_log(
        &self,
        store: &Store,
        writer: WriterId,
    ) -> Result<Vec<(Seq, Value)>, AdminError> {
        let acts = store.contents_in_log(writer, EventKind::PrincipalAct)?;

        self.filled(store, writer, acts)
    }

    /// `acts`, the principal acts read in `writer`'s log, each purged one
    /// holding what its tombstone keeps of it.
    fn filled(
        &self,
        store: &Store,
        writer: WriterId,
        acts: Vec<(Seq, Option<Value>)>,
    ) -> Result<Vec<(Seq, Value)>, AdminError> {
        let is_kept = |seq| self.fields.contains_key(&Address::new(writer, seq));
        let mut erased = acts.iter().filter(|(_, content)| content.is_none());
        // One purged since these tombstones were read has a newer one.
        let newer = if erased.all(|(seq, _)| is_kept(*seq)) {
            None
        } else {
            Some(Self::read(store, &self.devices)?)
        };
        let fields = &newer.as_ref().unwrap_or(self).fields;

        acts.into_iter()
            .map(|(seq, content)| {
                let kept = || fields.get(&Address::new(writer, seq)).cloned();
                let content = content.or_else(kept).ok_or(AdminError::Node(NOT_KEPT))?;

                Ok((seq, content))
            })
            .collect()
    }
}

/// The content of the principal act at each of `addresses`, a purged one
/// holding what the tombstones in the device seats of `room`, the node's
/// personal room, keep of it. An address with no principal act has none.
/// The tombstones are read once, and only for a purged act.
///
/// # Errors
///
/// Fails when the store does, and when no tombstone keeps anything of a
/// purged act, as [`KeptActs::acts`] does.
pub fn principal_acts_at(
    store: &Store,
    room: RoomId,
    addresses: &[Address],
) -> Result<BTreeMap<Address, Value>, AdminError> {
    let (mut found, mut purged) = (BTreeMap::new(), Vec::new());
    for address in addresses {
        let stored = store.event(*address)?;
        let act = stored.filter(|s| s.link.header.kind == EventKind::PrincipalAct);
        match act.map(|s| s.content) {
            Some(Some(content)) => {
                found.insert(*address, content);
            }
            Some(None) => purged.push(address),
            None => {}
        }
    }
    if !purged.is_empty() {
        let devices = quarantine::device_writers(store, room)?;
        let mut kept = KeptActs::read(store, &devices)?.fields;
        for address in purged {
            let act = kept.remove(address).ok_or(AdminError::Node(NOT_KEPT))?;
            found.insert(*address, act);
        }
    }

    Ok(found)
}

/// `writer`'s log, each purged principal act holding the structural
/// fields the tombstones of `devices` keep of it. What it holds is for
/// deriving from, never for checking against a commitment.
///
/// # Errors
///
/// Fails when the store does.
pub fn log(
    store: &Store,
    devices: &[WriterId],
    writer: WriterId,
) -> Result<Vec<Stored>, AdminError> {
    let kept = KeptActs::read(store, devices)?.fields;
    let mut log = store.log(writer)?;
    for stored in &mut log {
        if stored.content.is_none() && stored.link.header.kind == EventKind::PrincipalAct {
            stored.content = kept.get(&stored.link.header.address).cloned();
        }
    }

    Ok(log)
}

#[cfg(test)]
mod tests;
