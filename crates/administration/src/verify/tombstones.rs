//! The tombstones of a record, checked against the events they name
//! (ADM-07, REC-17).

use std::collections::BTreeMap;

use key::signing::PublicKey;
use record::digest::RecordDigest;
use record::event::EventKind;
use record::id::{Address, WriterId};
use serde_json::Value;
use store::{Store, Stored, StoredSeat};

use super::{VerifyError, derive_failed};
use crate::purge::kept::ACTS;
use crate::purge::tombstone_writers::TombstoneWriters;
use crate::purge::{Tombstone, commitments_digest};

/// The tombstones of the record, each checked against the events it
/// names, with the writer whose log holds it.
pub(super) struct Purged(Vec<(WriterId, Tombstone)>);

impl Purged {
    /// Whether `stored` is an event a tombstone covers whose content is
    /// erased: the only content a record may lack, once [`explain`]
    /// finds the tombstone to count.
    ///
    /// [`explain`]: Self::explain
    pub(super) fn holds(&self, stored: &Stored) -> bool {
        let address = stored.link.header.address;

        erased(stored) && self.0.iter().any(|(_, t)| t.covers(address))
    }

    /// The structural fields a tombstone keeps of the purged act at
    /// `address`; none when no tombstone keeps one there.
    pub(super) fn kept(&self, address: Address) -> Option<&Value> {
        self.0
            .iter()
            .filter(|(_, t)| t.covers(address))
            .flat_map(|(_, t)| &t.acts)
            .find(|act| act.seq == address.seq)
            .map(|act| &act.fields)
    }

    /// Checks that each erased event of `held` lies under a tombstone
    /// that explains its loss: one in the log of a writer
    /// [`TombstoneWriters`] counts for the event's own. A record with no
    /// erased event asks nothing of the store.
    pub(super) fn explain(
        &self,
        store: &Store,
        node_key: &PublicKey,
        seats: &BTreeMap<WriterId, StoredSeat>,
        held: &BTreeMap<WriterId, Vec<Stored>>,
        full: &dyn Fn(Address) -> String,
    ) -> Result<(), VerifyError> {
        if !held.values().flatten().any(erased) {
            return Ok(());
        }
        let writers = TombstoneWriters::load(store, node_key).map_err(derive_failed)?;
        for (writer, log) in held {
            let counted = seats.get(writer).map_or(&[][..], |seat| writers.of(seat));
            let explains = |address| {
                self.0
                    .iter()
                    .any(|(by, t)| counted.contains(by) && t.covers(address))
            };
            let lost = log
                .iter()
                .filter(|s| erased(s))
                .map(|s| s.link.header.address)
                .find(|address| !explains(*address));
            if let Some(address) = lost {
                return Err(VerifyError::Content {
                    address: full(address),
                    removed: true,
                });
            }
        }

        Ok(())
    }
}

/// Whether nothing of the event's content is held: what a purge leaves.
fn erased(stored: &Stored) -> bool {
    stored.content.is_none() && stored.commitment_key.is_none() && stored.payload.is_none()
}

/// Every tombstone `held` records, checked: it names events of a writer
/// the record holds, its count and the digest of their commitments are
/// the chained headers', none of them keeps its content or key, and what
/// it keeps of one is a principal act's or a create room act's (ADM-07,
/// REC-17).
pub(super) fn checked(
    held: &BTreeMap<WriterId, Vec<Stored>>,
    full: &dyn Fn(Address) -> String,
) -> Result<Purged, VerifyError> {
    let mut out = Vec::new();
    for stored in held.values().flatten() {
        if stored.link.header.kind != EventKind::Tombstone {
            continue;
        }
        let at = full(stored.link.header.address);
        let wrong = |reason: &str| VerifyError::Tombstone {
            address: at.clone(),
            reason: reason.to_owned(),
        };
        // A digest of another hash is refused as one (REC-31), ahead of
        // what the tombstone says.
        let named = stored.content.as_ref().and_then(|c| c.get("commitments"));
        if let Some(Err(error)) = named.and_then(Value::as_str).map(RecordDigest::from_text) {
            return Err(VerifyError::Digest {
                address: Some(at),
                reason: error.to_string(),
            });
        }
        let tombstone = stored
            .content
            .as_ref()
            .and_then(Tombstone::from_value)
            .ok_or_else(|| wrong("it holds no range, count and digest"))?;
        let covered: Vec<&Stored> = held
            .get(&tombstone.writer)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter(|s| tombstone.covers(s.link.header.address))
            .collect();
        let hex: Vec<String> = covered
            .iter()
            .map(|s| s.link.header.commitment.to_string())
            .collect();
        let named = covered.len() as u64 == tombstone.count
            && covered.first().map(|s| s.link.header.address.seq) == Some(tombstone.first)
            && covered.last().map(|s| s.link.header.address.seq) == Some(tombstone.last);
        if !named {
            return Err(wrong("it names events the record does not hold"));
        }
        if commitments_digest(&hex) != tombstone.commitments {
            return Err(wrong(
                "the commitments of the events it names differ from its digest",
            ));
        }
        if covered
            .iter()
            .any(|s| s.content.is_some() || s.commitment_key.is_some())
        {
            return Err(wrong(
                "an event it names still keeps its content or its key",
            ));
        }
        let kept_other = tombstone.acts.iter().any(|act| {
            !covered
                .iter()
                .any(|s| s.link.header.address.seq == act.seq && ACTS.contains(&s.link.header.kind))
        });
        if kept_other {
            return Err(wrong(
                "it keeps an act that is no principal act or create room act it names",
            ));
        }
        out.push((stored.link.header.address.writer, tombstone));
    }

    Ok(Purged(out))
}

#[cfg(test)]
mod tests;
