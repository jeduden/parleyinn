//! What becomes of each writer of a copy (ADM-06, PEER-10): this node
//! holds it already, refuses a segment of it, refuses the whole backup
//! restore, or reinstates what it lacks of it. More events of a writer
//! this node's own device key certified are refused only until a backup
//! restore gives such a writer a new seat (ADM-06): PRV-09 exempts what
//! a backup restore reinstates from its own refusal. An event is told by
//! its record hash, which covers every event before it (REC-10), so none
//! of the content is read to compare two.

use std::collections::BTreeMap;

use key::certificate::SeatCertificate;
use record::digest::RecordDigest;
use record::id::{Address, Seq, WriterId};
use store::{Reinstate, Store, StoreError, StoredSeat};

use super::{Plan, Refusal};
use crate::AdminError;
use crate::node::Node;
use crate::refused_segment::{RefusedSegment, SegmentRefusalReason};

/// What the writers of a copy come to.
#[derive(Debug, Default)]
pub(super) struct Sorted {
    /// Everything but the pins.
    pub(super) plan: Plan,
    pub(super) refusals: Vec<Refusal>,
}

/// Sorts every writer of `copy`, against what `store`, the store of
/// `node`, holds of it.
pub(super) fn sort(store: &Store, node: &Node, copy: &Store) -> Result<Sorted, AdminError> {
    let mut sorted = Sorted::default();
    for writer in copy.writers()? {
        let seat = copy.seat(writer)?.ok_or_else(|| StoreError::Corrupt {
            address: None,
            what: format!("no seat of writer {writer}"),
        })?;
        sorted.add(store, node, copy, seat)?;
    }

    Ok(sorted)
}

impl Sorted {
    /// Sorts the writer of `seat`, a seat of `copy`.
    fn add(
        &mut self,
        store: &Store,
        node: &Node,
        copy: &Store,
        seat: StoredSeat,
    ) -> Result<(), AdminError> {
        let writer = seat.writer;
        let held = store.seat(writer)?;
        if held.as_ref().is_some_and(|held| *held != seat) {
            self.refusals.push(Refusal::OtherSeat { writer });
            return Ok(());
        }
        let compared = Compared::of(store, copy, writer)?;
        self.plan.already_held += compared.held;
        if let Some(seq) = compared.differs {
            let offered = &mut self.plan.offered;
            copy.visit_log(writer, &|_, _| true, &mut |s| offered.push(s.link))?;
            return self.refuse(copy, writer, seq, SegmentRefusalReason::SecondEventAtOneSeq);
        }
        match compared.lacking {
            None if held.is_some() => {}
            Some(range) if certified_by(node, &seat)? => {
                let reason = SegmentRefusalReason::ClaimsWriterOfThisNode;
                self.refuse(copy, writer, range.first, reason)?;
            }
            _ if seat.room == node.personal_room() => {
                self.refusals.push(Refusal::PersonalRoom { writer });
            }
            lacking => {
                if let Some(range) = lacking {
                    self.plan.events += range.last.get() - range.first.get() + 1;
                    self.plan.rooms.insert(seat.room);
                    let headers = copy.headers_digest(writer, range.first, range.last)?;
                    self.plan.headers.push(headers);
                    self.plan.reinstated.ranges.push(range);
                }
                if held.is_none() {
                    self.plan.reinstated.seats.push(seat);
                }
            }
        }

        Ok(())
    }

    /// Refuses, for `reason`, the segment of `copy` that holds the event
    /// of `writer` at `seq`, the first one refused: every later segment
    /// chains to it.
    fn refuse(
        &mut self,
        copy: &Store,
        writer: WriterId,
        seq: Seq,
        reason: SegmentRefusalReason,
    ) -> Result<(), AdminError> {
        let segment = copy
            .segments(writer)?
            .into_iter()
            .find(|s| s.first <= seq && seq <= s.last)
            .ok_or_else(|| StoreError::Corrupt {
                address: Some(Address::new(writer, seq)),
                what: "no segment holds it".to_owned(),
            })?;
        let refused = RefusedSegment::new(copy, segment, reason)?;
        self.plan.refused_segments.push(refused);

        Ok(())
    }
}

/// Whether the device key of `node` certified `seat`. The certificate
/// record is not asked for: a seat this node lost the record of is its
/// own still.
fn certified_by(node: &Node, seat: &StoredSeat) -> Result<bool, AdminError> {
    let certificate = SeatCertificate::from_value(&seat.certificate)?;

    Ok(certificate.certifying_key == node.device().public())
}

/// The events of one writer in a copy beside the ones held here.
#[derive(Debug, Default)]
struct Compared {
    /// How many are held here, the same by their hash.
    held: u64,
    /// The first that differs from the one held here at its seq.
    differs: Option<Seq>,
    /// Those not held here. They follow the newest event held, as no log
    /// has a gap, and the store reinstates no others.
    lacking: Option<Reinstate>,
}

impl Compared {
    /// The events of `writer` in `copy` beside the ones in `store`.
    fn of(store: &Store, copy: &Store, writer: WriterId) -> Result<Self, StoreError> {
        let here: BTreeMap<Seq, RecordDigest> = store
            .hashes(writer)?
            .into_iter()
            .map(|h| (h.seq, h.hash))
            .collect();
        let mut compared = Self::default();
        for event in copy.hashes(writer)? {
            let seq = event.seq;
            match here.get(&seq) {
                Some(hash) if *hash == event.hash => compared.held += 1,
                Some(_) => compared.differs = compared.differs.or(Some(seq)),
                None => {
                    let first = compared.lacking.map_or(seq, |range| range.first);
                    compared.lacking = Some(Reinstate {
                        writer,
                        first,
                        last: seq,
                    });
                }
            }
        }

        Ok(compared)
    }
}

#[cfg(test)]
mod tests;
