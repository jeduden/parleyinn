//! The copies a purge finds of what it erases (SEC-31), in any writer,
//! and in turn the copies of those:
//!
//! - The recorded recall results that name an event it purges, or, in a
//!   landmark, a range that holds one. What
//!   ParleyInn's own MCP server returned to an agent holds the content of
//!   each event it names, and the line the harness wrote of it is
//!   recorded like any other.
//! - The same line recorded again: another event under its harness `uuid`
//!   in its transcript directory with the same content (REC-04, REC-07).
//!   One with other content is an event of its own, and stays (I1).
//!
//! Every other line naming one may hold a copy as well, or more: it
//! stays, and the purge names it (I1, I6).

use std::collections::{BTreeMap, BTreeSet};

use record::event::EventKind;
use record::id::{Address, AddressRange, Seq};
use record::recall_result::{self, NamedEvents};
use record::repeated_line::same_content;
use serde_json::Value;
use store::{Erase, Scan, Store, Unread};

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
    lines: BTreeMap<Address, Vec<NamedEvents>>,
    /// The lines that could not be read to look for one, or to tell
    /// whether another holds the same.
    pub(super) unread: Unread,
}

/// What names an event a purge erases, or a copy of one.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Copies {
    /// One plan for each contiguous range of the copies among them, which
    /// go too, each for the reason the event does.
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
            let Some(text) = text(content) else {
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
    pub(super) fn copies(&mut self, store: &Store, plans: &[Plan]) -> Result<Copies, AdminError> {
        let mut erasing = Erasing::of(plans);
        let mut unsearched: Vec<Erase> = plans.iter().map(|p| p.erase).collect();
        while !unsearched.is_empty() {
            let mut found = Vec::new();
            for range in &unsearched {
                let (again, unread) = recorded_again(store, range, &erasing)?;
                self.unread.extend(unread);
                found.extend(erasing.take(again));
            }
            let mut results = Vec::new();
            for (line, named) in &self.lines {
                for named in named.iter().filter(|n| n.recalled) {
                    let of = erasing.copied_by(store, named)?;
                    results.extend(of.map(|of| (of, *line)));
                }
            }
            found.extend(erasing.take(results));
            unsearched = found.into_iter().map(alone).collect();
        }
        let gone = |a: Address| erasing.reason(a).is_some();
        let possible = self
            .lines
            .iter()
            .filter(|(line, named)| {
                let mut quoted = named.iter().filter(|n| !n.recalled);
                !gone(**line) && quoted.any(|n| erasing.first_in(&n.range).is_some())
            })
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

/// The range that holds the event at `address` alone.
fn alone(address: Address) -> Erase {
    Erase {
        writer: address.writer,
        first: address.seq,
        last: address.seq,
    }
}

/// Each line of `range` with each event that holds the same line again
/// and that `erasing` does not take yet; and the events that could not be
/// read to tell.
fn recorded_again(
    store: &Store,
    range: &Erase,
    erasing: &Erasing<'_>,
) -> Result<(Vec<(Address, Address)>, Unread), AdminError> {
    let mut again = Vec::new();
    let goes = |address| erasing.reason(address).is_some();
    let unread = store.repeated_lines(range, &goes, &mut |(line, held), (other, found)| {
        let texts = text(held).zip(text(found));
        if texts.is_some_and(|(held, found)| same_content(held, found)) {
            again.push((line, other));
        }
        texts.is_some()
    })?;

    Ok((again, unread))
}

/// The redacted line an event's `content` holds.
fn text(content: &Value) -> Option<&str> {
    content["text"].as_str()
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

    /// Takes the second event of each of `copies` that it does not take
    /// yet, for the reason the first goes, where that one does; returns
    /// those it took.
    fn take(&mut self, copies: impl IntoIterator<Item = (Address, Address)>) -> Vec<Address> {
        let mut taken = Vec::new();
        for (of, copy) in copies {
            if self.reason(copy).is_some() {
                continue;
            }
            if let Some(reason) = self.reason(of) {
                self.copies.insert(copy, reason);
                taken.push(copy);
            }
        }

        taken
    }

    /// The ranges within `range` that go.
    fn within<'r>(&'r self, range: &'r AddressRange) -> impl Iterator<Item = AddressRange> + 'r {
        let clipped = |first: Address, last: Seq| AddressRange {
            first: first.max(range.first),
            last: last.min(range.last),
        };
        // The one plan that may begin before the range reaches into it.
        let before = self.planned.range(..range.first).next_back();
        let planned = before
            .into_iter()
            .chain(self.planned.range(range.first..=range.end()))
            .map(|(_, plan)| plan.erase)
            .filter(|e| e.writer == range.first.writer && e.last >= range.first.seq)
            .map(move |e| clipped(Address::new(e.writer, e.first), e.last));
        let copies = self.copies.range(range.first..=range.end());

        planned.chain(copies.map(|(copy, _)| AddressRange::one(*copy)))
    }

    /// The first event of `range` that goes.
    fn first_in(&self, range: &AddressRange) -> Option<Address> {
        self.within(range).map(|r| r.first).min()
    }

    /// An event that goes of which the recall result that names `named`
    /// holds a copy. A landmark holds one of each event of its range but
    /// those a purge had erased when it was derived: it says how many, so
    /// it holds one once more than that are gone.
    fn copied_by(&self, store: &Store, named: &NamedEvents) -> Result<Option<Address>, AdminError> {
        let Some(first) = self.first_in(&named.range) else {
            return Ok(None);
        };
        if named.purged == 0 {
            return Ok(Some(first));
        }
        let before: BTreeSet<Seq> = store.erased_in(&named.range)?.into_iter().collect();
        let mut gone = before.clone();
        for range in self.within(&named.range) {
            let seqs = std::iter::successors(Some(range.first.seq), |s| s.next());
            gone.extend(seqs.take_while(|s| *s <= range.last));
        }

        if gone.len() as u64 <= named.purged {
            return Ok(None);
        }
        // One gone before it was derived may be among them: another is surer.
        let now = gone.iter().find(|s| !before.contains(s));
        let of = |seq: &Seq| Address::new(named.range.first.writer, *seq);

        Ok(Some(now.map_or(first, of)))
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
