//! The copies a purge finds of what it erases (SEC-31): the recorded
//! recall results, in any writer, that name an event it purges, and in
//! turn those naming such a recall result. What ParleyInn's own MCP
//! server returned to an agent holds the content of each event it names,
//! and the line the harness wrote of it is recorded like any other.
//! Every other line naming one may hold a copy as well, or more: it
//! stays, and the purge names it (I1, I6).

use std::collections::BTreeMap;

use record::event::EventKind;
use record::id::{Address, Seq};
use record::recall_result::{self, NamedEvent};
use store::{Scan, Store, Unread};

use super::{Plan, Reason, planned};
use crate::AdminError;

/// The kinds of event that may hold a recall result: a transcript line,
/// read or not.
const COPYING: [EventKind; 2] = [EventKind::TranscriptLine, EventKind::UnparsedLine];

/// The recorded lines whose envelopes name events.
pub(super) struct EnvelopeLines {
    /// How far the record was read for them.
    pub(super) scan: Scan,
    /// Each, with the events it names.
    lines: BTreeMap<Address, Vec<NamedEvent>>,
    /// The lines that could not be read to look for one.
    pub(super) unread: Unread,
}

/// What names an event a purge erases, or a copy of one.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Copies {
    /// One plan for each contiguous range of the recall results among
    /// them: copies, which go too, each for the reason the event does.
    pub(super) plans: Vec<Plan>,
    /// Every other line: it may hold a copy, and stays.
    pub(super) possible: Vec<Address>,
}

impl EnvelopeLines {
    /// Those of a record not read yet.
    pub(super) fn new() -> Self {
        Self {
            scan: Scan::new(&COPYING, recall_result::ENVELOPE_KEY),
            lines: BTreeMap::new(),
            unread: Unread::new(),
        }
    }

    /// Adds the lines recorded since it last read `store`: the first
    /// time, every line there is, so this is not for a hook's budget.
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    pub(super) fn read_on(&mut self, store: &Store) -> Result<(), AdminError> {
        let lines = &mut self.lines;
        let unread = store.scan(&mut self.scan, &mut |address, class, content| {
            let Some(text) = content["text"].as_str() else {
                return false;
            };
            let named = recall_result::named_events(class, text);
            if !named.is_empty() {
                lines.insert(address, named);
            }
            true
        })?;
        self.unread.extend(unread);

        Ok(())
    }

    /// The copies a purge of `plans` leaves behind, and the lines that
    /// may hold one.
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    pub(super) fn copies(&self, store: &Store, plans: &[Plan]) -> Result<Copies, AdminError> {
        let mut erasing = Erasing::of(plans);
        loop {
            let before = erasing.copies.len();
            for (line, named) in &self.lines {
                if erasing.reason(*line).is_some() {
                    continue;
                }
                let mut recalled = named.iter().filter(|n| n.recalled);
                if let Some(reason) = recalled.find_map(|n| erasing.reason(n.address)) {
                    erasing.copies.insert(*line, reason);
                }
            }
            if erasing.copies.len() == before {
                break;
            }
        }
        let gone = |a: Address| erasing.reason(a).is_some();
        let possible = self
            .lines
            .iter()
            .filter(|(line, named)| !gone(**line) && named.iter().any(|n| gone(n.address)))
            .map(|(line, _)| *line)
            .collect();
        let mut plans = Vec::new();
        for (first, last, reason) in contiguous(erasing.copies) {
            let events = store.range_events(first.writer, first.seq, last)?;
            plans.push(Plan {
                copy: true,
                ..planned(first.writer, &events, Vec::new(), &reason)
            });
        }

        Ok(Copies { plans, possible })
    }
}

/// What a purge erases: what was planned, and the copies found so far.
struct Erasing<'p> {
    /// Each plan by the first address of its range.
    planned: BTreeMap<Address, &'p Plan>,
    copies: BTreeMap<Address, Reason>,
}

impl<'p> Erasing<'p> {
    fn of(plans: &'p [Plan]) -> Self {
        Self {
            planned: plans
                .iter()
                .map(|p| (Address::new(p.erase.writer, p.erase.first), p))
                .collect(),
            copies: BTreeMap::new(),
        }
    }

    /// Why the event at `address` goes, if it does.
    fn reason(&self, address: Address) -> Option<Reason> {
        let planned = self.planned.range(..=address).next_back();

        planned
            .filter(|(_, plan)| plan.tombstone.covers(address))
            .map(|(_, plan)| plan.reason())
            .or_else(|| self.copies.get(&address).cloned())
    }
}

/// `lines` as the ranges of one writer they fill for one reason: the
/// first address and the last seq of each.
fn contiguous(lines: BTreeMap<Address, Reason>) -> Vec<(Address, Seq, Reason)> {
    let mut ranges: Vec<(Address, Seq, Reason)> = Vec::new();
    for (line, reason) in lines {
        match ranges.last_mut() {
            Some((first, last, of))
                if first.writer == line.writer
                    && last.next() == Some(line.seq)
                    && *of == reason =>
            {
                *last = line.seq;
            }
            _ => ranges.push((line, line.seq, reason)),
        }
    }

    ranges
}

#[cfg(test)]
mod tests;
