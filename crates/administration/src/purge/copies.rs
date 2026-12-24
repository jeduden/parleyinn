//! The copies a purge finds of what it erases (SEC-31): the recorded
//! lines, in any writer, whose recall results name an event it purges,
//! and in turn those naming such a line. A recall result an agent
//! received holds the content of each event it names, and the line the
//! harness wrote of it is recorded like any other.

use std::collections::BTreeMap;

use record::event::EventKind;
use record::id::{Address, Seq};
use record::recall_result;
use store::{Scan, Store, Unread};

use super::{Plan, Reason, planned};
use crate::AdminError;

/// The kinds of event that may hold a recall result: a transcript line,
/// read or not.
const COPYING: [EventKind; 2] = [EventKind::TranscriptLine, EventKind::UnparsedLine];

/// The recorded lines that hold a recall result.
pub(super) struct RecallResults {
    /// How far the record was read for them.
    pub(super) scan: Scan,
    /// Each, with the addresses its recall results name.
    lines: BTreeMap<Address, Vec<Address>>,
    /// The lines that could not be read to look for one.
    pub(super) unread: Unread,
}

impl RecallResults {
    /// Those of a record not read yet.
    pub(super) fn new() -> Self {
        Self {
            scan: Scan::new(
                &COPYING,
                &recall_result::QUOTING,
                recall_result::ENVELOPE_KEY,
            ),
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
        let unread = store.scan(&mut self.scan, &mut |address, content| {
            let text = content["text"].as_str().unwrap_or_default();
            let named = recall_result::addresses(text);
            if !named.is_empty() {
                lines.insert(address, named);
            }
        })?;
        self.unread.extend(unread);

        Ok(())
    }

    /// The copies `plans` leave behind: one plan for each contiguous
    /// range of the lines naming an event they purge, or naming such a
    /// line, each for the reason the event it names goes.
    ///
    /// # Errors
    ///
    /// Fails when the store does.
    pub(super) fn naming(&self, store: &Store, plans: &[Plan]) -> Result<Vec<Plan>, AdminError> {
        let by_start: BTreeMap<Address, &Plan> = plans
            .iter()
            .map(|p| (Address::new(p.erase.writer, p.erase.first), p))
            .collect();
        let purging = |a: Address| {
            let (_, plan) = by_start.range(..=a).next_back()?;
            plan.tombstone.covers(a).then(|| plan.reason())
        };
        let mut found: BTreeMap<Address, Reason> = BTreeMap::new();
        loop {
            let before = found.len();
            for (line, named) in &self.lines {
                if found.contains_key(line) || purging(*line).is_some() {
                    continue;
                }
                let reason = named
                    .iter()
                    .find_map(|a| purging(*a).or_else(|| found.get(a).cloned()));
                found.extend(reason.map(|reason| (*line, reason)));
            }
            if found.len() == before {
                break;
            }
        }

        contiguous(found)
            .into_iter()
            .map(|(first, last, reason)| {
                let events = store.range_events(first.writer, first.seq, last)?;

                Ok(Plan {
                    copy: true,
                    ..planned(first.writer, &events, Vec::new(), &reason)
                })
            })
            .collect()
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
