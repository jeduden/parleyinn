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
use record::id::{Address, Seq, WriterId};
use serde_json::{Map, Value, json};
use store::{Store, Stored};

use super::Tombstone;
use crate::AdminError;

/// The kinds of act a tombstone keeps the structural fields of.
pub const ACTS: [EventKind; 2] = [EventKind::PrincipalAct, EventKind::CreateRoom];

/// The fields of an act that are its structure. Every other field, such
/// as a reason, a pin's text or a room's title, is its text and goes
/// with it. Only a create room act holds a `nonce`, which its room id
/// derives from (LANE-35).
const STRUCTURAL: [&str; 20] = [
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
    "ranges",
    "scope",
    "path_digest",
    "room",
    "nonce",
    "pin_type",
    "priority",
];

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
/// tombstones in the logs of `devices` keep.
fn kept_acts(store: &Store, devices: &[WriterId]) -> Result<BTreeMap<Address, Value>, AdminError> {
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

    Ok(out)
}

/// The content of each principal act of `writer`, in seq order, a
/// purged one holding what the tombstones of `devices` keep of it, and
/// no create room act. A purged act's kind, which its chained header
/// still holds, tells the two apart, whatever a tombstone keeps of it.
/// It reads the acts, the tombstones and the kind of each purged act
/// alone, as every recall does.
///
/// # Errors
///
/// Fails when the store does.
pub fn acts(
    store: &Store,
    devices: &[WriterId],
    writer: WriterId,
) -> Result<Vec<(Seq, Value)>, AdminError> {
    let held = store.contents(writer, EventKind::PrincipalAct)?;

    with_purged(store, devices, writer, held)
}

/// [`acts`] of those the log itself holds whole
/// ([`Store::contents_in_log`]), for what derives only from acts that
/// short: another act's content lost from the payload store (REC-09) fails
/// no read of theirs. A purged act's fields read wherever its tombstone's
/// content lies.
///
/// # Errors
///
/// Fails when the store does, a tombstone's lost content included.
pub fn acts_in_log(
    store: &Store,
    devices: &[WriterId],
    writer: WriterId,
) -> Result<Vec<(Seq, Value)>, AdminError> {
    let held = store.contents_in_log(writer, EventKind::PrincipalAct)?;

    with_purged(store, devices, writer, held)
}

/// `held`, the principal acts read in `writer`'s log, with what the
/// tombstones of `devices` keep of its purged ones, in seq order. The
/// tombstones are read after `held`, so an act purged in between is in
/// both, and what its tombstone keeps of it is what is given.
pub(super) fn with_purged(
    store: &Store,
    devices: &[WriterId],
    writer: WriterId,
    held: Vec<(Seq, Value)>,
) -> Result<Vec<(Seq, Value)>, AdminError> {
    let mut acts: BTreeMap<Seq, Value> = held.into_iter().collect();
    for (address, fields) in kept_acts(store, devices)? {
        if address.writer == writer && is_principal_act(store, address)? {
            acts.insert(address.seq, fields);
        }
    }

    Ok(acts.into_iter().collect())
}

/// Whether the event at `address` is a principal act, by its kind.
fn is_principal_act(store: &Store, address: Address) -> Result<bool, AdminError> {
    let facts = store.event_facts(address)?;

    Ok(facts.is_some_and(|f| f.kind == EventKind::PrincipalAct))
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
    let kept = kept_acts(store, devices)?;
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
