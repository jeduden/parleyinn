//! The causes that refuse a whole backup restore for what would be
//! reinstated (ADM-06): reinstating it would take a quarantine or a purge
//! out of effect, or bring one into effect, that no principal act here
//! took (SEC-12, ADM-07), leave an event citing one the record lacks
//! (REC-10), or leave a writer out of the search index (REC-11).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use record::digest::RecordDigest;
use record::event::EventKind;
use record::id::{Address, Seq, WriterId};
use store::search_index::slot_of;
use store::{Reinstated, SeenHead, Store, StoreError, StoredSeat};

use super::{Refusal, nodes};
use crate::AdminError;
use crate::act::{Recorded, acts_in};
use crate::node::Node;
use crate::purge::kept::{ACTS, KeptActs};
use crate::purge::{self, Scope, Tombstone};
use crate::quarantine::{QuarantineSet, Selector, device_writers};

/// Every cause that refuses reinstating `taken` of `copy` in `store`, the
/// store of `node`.
pub(super) fn find(
    store: &Store,
    node: &Node,
    copy: &Store,
    taken: &Reinstated,
) -> Result<Vec<Refusal>, AdminError> {
    let mut found = quarantines_in_force(store, copy)?;
    found.extend(purged_in_the_copy(store, copy, taken)?);
    found.extend(acts_here(store, node, copy, taken)?);
    found.extend(cited_events_lacking(store, copy, taken)?);
    found.extend(shared_index_slots(store, taken)?);

    Ok(found)
}

/// The causes that the purges and the quarantines of this node make. They
/// read the same with `taken` in `store`, so a backup restore looks for
/// them again before it commits: the principal may have purged, or
/// quarantined or released, since it was planned.
pub(super) fn acts_here(
    store: &Store,
    node: &Node,
    copy: &Store,
    taken: &Reinstated,
) -> Result<Vec<Refusal>, AdminError> {
    let mut found = purged_here(store, node, copy, taken)?;
    found.extend(quarantined_runs(store, node, copy, taken)?);

    Ok(found)
}

/// The quarantines in force in the copy, in whichever node's device seat,
/// whose act this node does not hold. One it holds is its own, or was
/// released where the copy it came from was taken.
fn quarantines_in_force(store: &Store, copy: &Store) -> Result<Vec<Refusal>, AdminError> {
    let mut found = Vec::new();
    for devices in nodes(copy)? {
        for active in QuarantineSet::load(copy, &devices)?.active() {
            let act = Address::new(active.writer, active.act);
            if !both_hold(store, copy, act)? {
                found.push(Refusal::QuarantineInForce { act });
            }
        }
    }

    Ok(found)
}

/// The events whose content this node holds and a tombstone among `taken`
/// names, each contiguous range of them once: reinstated, the tombstone
/// would say of them what is not so here. Another writer here may hold
/// the same content, which no tombstone names: that is not looked for.
fn purged_in_the_copy(
    store: &Store,
    copy: &Store,
    taken: &Reinstated,
) -> Result<Vec<Refusal>, AdminError> {
    let mut named = BTreeMap::new();
    for tombstone in tombstones(copy, taken)? {
        named.extend(still_held(store, copy, &tombstone)?);
    }
    let mut found: Vec<Refusal> = Vec::new();
    for (at, kind) in named {
        let author = match kind {
            kind if ACTS.contains(&kind) => store.seat(at.writer)?.map(|s| s.seat),
            _ => None,
        };
        if let Some(Refusal::PurgedInTheCopy {
            writer,
            last,
            author: known,
            ..
        }) = found.last_mut()
            && *writer == at.writer
            && last.next() == Some(at.seq)
        {
            *last = at.seq;
            *known = known.or(author);
        } else {
            found.push(Refusal::PurgedInTheCopy {
                writer: at.writer,
                first: at.seq,
                last: at.seq,
                author,
            });
        }
    }

    Ok(found)
}

/// The tombstones among `taken`. One that does not read is passed over:
/// the check of the whole record refuses it before the commit.
fn tombstones(copy: &Store, taken: &Reinstated) -> Result<Vec<Tombstone>, StoreError> {
    let mut found = Vec::new();
    for range in &taken.ranges {
        let held = copy.contents(range.writer, EventKind::Tombstone)?;
        let new = held
            .iter()
            .filter(|(seq, _)| range.first <= *seq && *seq <= range.last);
        found.extend(new.filter_map(|(_, content)| Tombstone::from_value(content)));
    }

    Ok(found)
}

/// The events `tombstone` names in `copy` whose content `store` holds,
/// with their kinds: the same events, by their commitments.
fn still_held(
    store: &Store,
    copy: &Store,
    tombstone: &Tombstone,
) -> Result<Vec<(Address, EventKind)>, StoreError> {
    let (writer, first, last) = (tombstone.writer, tombstone.first, tombstone.last);
    let purged: BTreeSet<_> = copy
        .range_events(writer, first, last)?
        .into_iter()
        .map(|e| (e.seq, e.commitment))
        .collect();

    Ok(store
        .range_events(writer, first, last)?
        .into_iter()
        .filter(|e| !e.erased && purged.contains(&(e.seq, e.commitment)))
        .map(|e| (Address::new(writer, e.seq), e.kind))
        .collect())
}

/// The purge acts of this node, under whichever device key it took them,
/// whose scope covers events that would be reinstated: what the principal
/// purged here would be back. The copy holds none of them: one it holds
/// was taken before the copy was. Which transcript lines a scope of time
/// covers is the copy's unverified word, as a line's timestamp is no part
/// of its record hash. A range purge has no scope; what it erased is held
/// here still, without its content, and the content is not looked for in
/// the events of other writers that the copy would bring.
fn purged_here(
    store: &Store,
    node: &Node,
    copy: &Store,
    taken: &Reinstated,
) -> Result<Vec<Refusal>, AdminError> {
    let mut found = Vec::new();
    if taken.ranges.is_empty() {
        return Ok(found);
    }
    let devices = device_writers(store, node.personal_room())?;
    let kept = KeptActs::read(store, &devices)?;
    for device in &devices {
        for taken_here in acts_in(store, &kept, *device)? {
            let Recorded { name, content, .. } = &taken_here;
            let Some(words) = content.get("scope").filter(|_| name == purge::ACT) else {
                continue;
            };
            let act = Address::new(taken_here.writer, taken_here.seq);
            if both_hold(store, copy, act)? {
                continue;
            }
            let scope = words.as_str().and_then(Scope::parse);
            let covers = match &scope {
                Some(scope) => purge::takes(copy, scope, &taken.ranges)?,
                None => true,
            };
            if covers {
                found.push(Refusal::PurgedHere { act, scope });
            }
        }
    }

    Ok(found)
}

/// The runs quarantined here by name whose writers would be reinstated
/// with nothing to hold them out: which run a writer records is no part
/// of the record, so a reinstated writer has no run name (SEC-12). The
/// name a writer has in the copy is the copy's unverified word: a copy
/// that leaves it out or gives another passes here.
fn quarantined_runs(
    store: &Store,
    node: &Node,
    copy: &Store,
    taken: &Reinstated,
) -> Result<Vec<Refusal>, AdminError> {
    let set = QuarantineSet::load(store, &device_writers(store, node.personal_room())?)?;
    let is_quarantined = |run: &str| {
        let mut selectors = set.active().iter().map(|a| &a.selector);
        selectors.any(|s| matches!(s, Selector::Run(name) if name == run))
    };
    let seats = taken.seats.iter().map(|s| s.writer);
    let writers: BTreeSet<_> = seats.chain(taken.ranges.iter().map(|r| r.writer)).collect();
    let mut found = Vec::new();
    for ingested in copy.ingested_runs()? {
        let (writer, run) = (ingested.writer, ingested.run_name());
        if !writers.contains(&writer) || !is_quarantined(&run) {
            continue;
        }
        let seat = copy.seat(writer)?;
        if !seat.is_some_and(|seat| holds_writer(&set, &seat)) {
            found.push(Refusal::QuarantinedRun { run, writer });
        }
    }

    Ok(found)
}

/// Whether `set` holds every event of the writer of `seat`, whatever run
/// it records: by that writer, its author or its room.
fn holds_writer(set: &QuarantineSet, seat: &StoredSeat) -> bool {
    set.active().iter().any(|a| match &a.selector {
        Selector::Writer(writer) => *writer == seat.writer,
        Selector::Author(author) => *author == seat.seat,
        Selector::Room(room) => *room == seat.room,
        _ => false,
    })
}

/// The writers whose events those of `taken` cite though this node neither
/// holds them, by their hash, nor would reinstate them: each once, by the
/// first event found to cite it. Every event cites the newest of the other
/// writers of its room, so one refused segment may keep its whole node out.
fn cited_events_lacking(
    store: &Store,
    copy: &Store,
    taken: &Reinstated,
) -> Result<Vec<Refusal>, AdminError> {
    let ranges: BTreeMap<_, _> = taken.ranges.iter().map(|r| (r.writer, r)).collect();
    let mut held = Held::new(store);
    let mut found = BTreeMap::new();
    for range in &taken.ranges {
        for (seq, head) in copy.cited_heads(range.writer, range.first, range.last)? {
            let cited = head.address;
            let taken_too = ranges
                .get(&cited.writer)
                .is_some_and(|r| r.first <= cited.seq && cited.seq <= r.last);
            if taken_too || found.contains_key(&cited.writer) || held.holds(&head)? {
                continue;
            }
            let citing = Address::new(range.writer, seq);
            found.insert(cited.writer, Refusal::CitesLackingEvent { citing, cited });
        }
    }

    Ok(found.into_values().collect())
}

/// The hashes of the events a store holds, each writer's read once.
struct Held<'s> {
    store: &'s Store,
    hashes: BTreeMap<WriterId, BTreeMap<Seq, RecordDigest>>,
}

impl<'s> Held<'s> {
    fn new(store: &'s Store) -> Self {
        let hashes = BTreeMap::new();

        Self { store, hashes }
    }

    /// Whether the store holds the event `head` names, by its hash.
    fn holds(&mut self, head: &SeenHead) -> Result<bool, StoreError> {
        let writer = head.address.writer;
        let hashes = match self.hashes.entry(writer) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(unread) => {
                let held = self.store.hashes(writer)?;
                unread.insert(held.into_iter().map(|h| (h.seq, h.hash)).collect())
            }
        };

        Ok(hashes.get(&head.address.seq) == Some(&head.head))
    }
}

/// The writers that would be reinstated and share a search index slot
/// with the writer that holds it here, or with one another: the index
/// would leave one of the two out, and never evicts a writer for one
/// reinstated (REC-11). The store looks again before it writes any.
fn shared_index_slots(store: &Store, taken: &Reinstated) -> Result<Vec<Refusal>, AdminError> {
    let mut slots = BTreeMap::new();
    let mut found = Vec::new();
    for writer in taken.ranges.iter().map(|r| r.writer) {
        let first = *slots.entry(slot_of(writer)).or_insert(writer);
        let shares = (first != writer).then_some(first);
        if let Some(with) = store.search_index_slot_holder(writer)?.or(shares) {
            found.push(Refusal::SharedIndexSlot { writer, with });
        }
    }

    Ok(found)
}

/// Whether both stores hold the same event at `address`, by its record
/// hash.
fn both_hold(store: &Store, copy: &Store, address: Address) -> Result<bool, StoreError> {
    let here = store.event(address)?.map(|e| e.link.hash);
    let there = copy.event(address)?.map(|e| e.link.hash);

    Ok(here.is_some() && here == there)
}

#[cfg(test)]
mod tests;
