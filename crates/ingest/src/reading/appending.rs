//! The appending of a source's windows (REC-03, SEC-05): each window's
//! plan goes to its writers, and moves the ingest position and the
//! consumed-prefix hash with it, before the next window is read.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use administration::node::Node;
use key::random::Entropy;
use provenance::Classifier;
use record::id::{Address, WriterId};
use store::source::{Span, Zeroed};
use store::{Position, Source, Store};

use super::found::Tally;
use super::plan::{Plan, Planner, Read};
use super::resume::{Resume, as_index};
use super::{
    Observing, Recorded, Runs, Said, Seen, choose_owners, hold, record_observed, refused_from,
    transactions,
};
use crate::survey::{Chunk, Survey};
use crate::{IngestError, Inputs};

/// What plans each window's lines, keeping what it learnt of the windows
/// before.
pub(super) struct Planning<'p, 'n, 'r, 'c> {
    pub(super) planner: &'p mut Planner<'n>,
    pub(super) classifier: &'p mut Classifier<'c>,
    pub(super) runs: &'p mut Runs<'r>,
    pub(super) plan: &'p mut Plan,
}

/// The appending of a source's windows, one after the other.
pub(super) struct Appending<'s> {
    pub(super) source: &'s Source,
    /// The offset the first line to record starts at.
    from: u64,
    /// How many lines the windows read so far hold.
    number: u64,
    /// The position after the last line appended or refused.
    position: Position,
    /// The consumed-prefix hash up to that position.
    hash: Zeroed<'s>,
    /// The bytes between that position and the window being appended,
    /// which the hash has not taken: the newline written after a line was
    /// read without one.
    carry: Vec<u8>,
    /// How many line events landed, and of how many lines to read.
    pub(super) landed: usize,
    pub(super) lines: usize,
    pub(super) by_writer: BTreeMap<WriterId, usize>,
    /// What was found of the lines that landed or were refused, and the
    /// address of each that may hold a copy of a purged event.
    pub(super) tally: Tally,
    pub(super) possible_copies: Vec<Address>,
    /// The writers whose last line appended closed no segment.
    open: BTreeSet<WriterId>,
    said: Said,
    /// Whether it came to a line to append or refuse, and whether it
    /// passed every one.
    pub(super) begun: bool,
    pub(super) whole: bool,
    /// Whether the deadline passed with lines left.
    pub(super) cut: bool,
}

/// What an ingest recorded of the lines it appended beside them.
#[derive(Debug, Default)]
pub(super) struct Followed {
    pub(super) hold_started: bool,
    pub(super) owners_chosen: usize,
    pub(super) observed: Recorded,
}

impl<'s> Appending<'s> {
    pub(super) fn new(resume: &'s Resume, survey: &Survey) -> Self {
        Self {
            source: &resume.source,
            from: resume.source.position.offset,
            number: 0,
            position: Position {
                seen: survey.len,
                ..resume.source.position.clone()
            },
            hash: Zeroed::new(&resume.source.purged),
            carry: Vec::new(),
            landed: 0,
            lines: as_index(survey.lines.saturating_sub(resume.source.position.lines)),
            by_writer: BTreeMap::new(),
            tally: Tally::default(),
            possible_copies: Vec::new(),
            open: BTreeSet::new(),
            said: Said::default(),
            begun: false,
            whole: false,
            cut: false,
        }
    }

    /// Plans and appends each window of `survey` until a line is held or
    /// the deadline has passed, after a window or as it was planned; then
    /// closes the segments left open and moves the position to where
    /// reading stopped.
    pub(super) fn all(
        &mut self,
        store: &mut Store,
        survey: &Survey,
        read: &Read<'_>,
        planning: &mut Planning<'_, '_, '_, '_>,
        observing: &mut Observing<'_>,
        entropy: &mut dyn Entropy,
    ) -> Result<(), IngestError> {
        for chunk in survey.windows()? {
            let chunk = chunk?;
            let lines = chunk.lines();
            let consumed = lines.partition_point(|l| l.offset < self.from);
            chunk.hash(survey.path(), (chunk.base, self.from), &mut self.hash)?;
            // The lines read before, replayed, so a result finds its call.
            for line in &lines[..consumed] {
                planning.classifier.line(line.text);
            }
            self.cut = planning.planner.plan(
                store,
                planning.runs,
                planning.classifier,
                read,
                &lines[consumed..],
                self.number + consumed as u64,
                planning.plan,
                entropy,
            )?;
            self.number += lines.len() as u64;
            let plan = &planning.plan;
            self.begun |= !plan.events.is_empty() || plan.refused_to.is_some();
            self.window(
                store,
                (&chunk, survey.path()),
                planning.plan,
                observing,
                entropy,
            )?;
            if planning.plan.hold {
                break;
            }
            self.cut = self.cut || (chunk.end() < survey.len && (read.passed)());
            if self.cut {
                break;
            }
        }
        for writer in &self.open {
            store.close_segment(*writer)?;
        }
        store.advance(self.source.id, &self.position)?;
        observing.flush(store, Some(self.position.offset), entropy)?;
        self.whole = !self.cut;

        Ok(())
    }

    /// Appends what `plan` holds of the window `chunk` of the source at
    /// `path` to its writers a transaction at a time, each moving the
    /// source's position past the lines it covers, and takes the events
    /// out of the plan. A transaction holds one writer's run of
    /// consecutive lines, at most a batch. Live, each hook observation
    /// goes to the main run's run seat in a transaction of its own, before
    /// the first line its hook fired before (REC-13, REC-19).
    fn window(
        &mut self,
        store: &mut Store,
        (chunk, path): (&Chunk, &Path),
        plan: &mut Plan,
        observing: &mut Observing<'_>,
        entropy: &mut dyn Entropy,
    ) -> Result<(), IngestError> {
        // The hash takes each refused copy of a purged line as zeros, as
        // it takes each purged line (SEC-31).
        for place in &plan.refused_places {
            self.hash.zero(Span {
                offset: place.offset,
                length: place.length,
            });
        }
        let mut addresses = Vec::with_capacity(plan.events.len());
        let appended = self.append(
            store,
            (chunk, path),
            plan,
            &mut addresses,
            observing,
            entropy,
        );
        // What landed says what it says, though a later line failed.
        self.keep(plan, &addresses, appended.is_ok());
        appended?;
        plan.clear();
        let rest = chunk.newline_after(self.position.offset);
        self.carry.extend_from_slice(rest.unwrap_or_default());

        Ok(())
    }

    /// Appends the events `plan` holds of the window `chunk`, pushing the
    /// address of each that landed to `addresses`, and moves the position
    /// past every line of it.
    fn append(
        &mut self,
        store: &mut Store,
        (chunk, path): (&Chunk, &Path),
        plan: &mut Plan,
        addresses: &mut Vec<Address>,
        observing: &mut Observing<'_>,
        entropy: &mut dyn Entropy,
    ) -> Result<(), IngestError> {
        let closes: Vec<bool> = plan.ends.iter().map(|(_, end, _)| *end).collect();
        let mut starts = observing.breaks(&plan.places);
        // A long line's event goes in a transaction of its own.
        starts.extend(plan.long.keys().flat_map(|&i| [i, i + 1]));
        for range in transactions(&plan.ends, &starts) {
            let (writer, end_of_segment, end) = plan.ends[range.end - 1];
            let first = plan.places[range.start].offset;
            let from = self.position.offset;
            observing.flush(store, Some(first), entropy)?;
            self.consume(chunk, path, end, plan.places[range.end - 1].line)?;
            let refused = refused_from(&plan.refused_places, from, end);
            let appended = match plan.long.get_mut(&range.start) {
                Some(text) => store.append_long_line(
                    writer,
                    &plan.events[range.start],
                    text.file(),
                    &plan.places[range.start],
                    closes[range.start],
                    self.source.id,
                    &self.position,
                    refused,
                ),
                None => store.append_lines_refusing(
                    writer,
                    &plan.events[range.clone()],
                    &plan.places[range.clone()],
                    &closes[range.clone()],
                    self.source.id,
                    &self.position,
                    refused,
                ),
            };
            addresses.extend(appended?);
            self.landed += range.len();
            *self.by_writer.entry(writer).or_insert(0) += range.len();
            if end_of_segment {
                self.open.remove(&writer);
            } else {
                self.open.insert(writer);
            }
        }
        // A refusal no recorded line follows still moves the position, or
        // the next read would refuse it again.
        let tail = self.position.offset;
        if let Some((line, end)) = plan.refused_to.filter(|(_, end)| *end > tail) {
            self.consume(chunk, path, end, line)?;
            let refused = refused_from(&plan.refused_places, tail, u64::MAX);
            store.advance_refusing(self.source.id, &self.position, refused)?;
        }

        Ok(())
    }

    /// Moves the position to `end`, just past line `line` of the window
    /// `chunk` of the source at `path`: from the position, so a line
    /// refused before is part of the prefix.
    fn consume(
        &mut self,
        chunk: &Chunk,
        path: &Path,
        end: u64,
        line: u64,
    ) -> Result<(), IngestError> {
        self.hash.update(&std::mem::take(&mut self.carry));
        chunk.hash(path, (self.position.offset, end), &mut self.hash)?;
        self.position = Position {
            offset: end,
            prefix: self.hash.digest(),
            lines: line,
            seen: self.position.seen,
        };

        Ok(())
    }

    /// Keeps, by address, what the lines of `plan` that landed at
    /// `addresses` say in the device seat, and what was found of them:
    /// of every line, refused ones too, when the window is `whole`, else
    /// up to the last that landed.
    fn keep(&mut self, plan: &mut Plan, addresses: &[Address], whole: bool) {
        let at = |index: usize| addresses.get(index).copied();
        self.said.prompts.extend(
            plan.prompts
                .drain(..)
                .filter_map(|(i, id, outcome)| Some((at(i)?, id, outcome))),
        );
        self.said.completions.extend(
            plan.completions
                .drain(..)
                .filter_map(|(i, id)| Some((at(i)?, id))),
        );
        let short = (!whole).then_some(addresses.len());
        std::mem::take(&mut plan.found).tally(short, &mut self.tally);
        let copies = self.tally.possible_copies.drain(..).filter_map(at);
        self.possible_copies.extend(copies);
    }

    /// Records what follows from the lines that landed, `followed` saying
    /// how far it came: the hold `plan` left, once every window was
    /// appended, the repeat owners chosen, and what the lines say in the
    /// device seat.
    pub(super) fn say(
        &self,
        store: &mut Store,
        node: &Node,
        (seen, inputs): (&Seen<'_>, &Inputs),
        plan: &Plan,
        followed: &mut Followed,
        entropy: &mut dyn Entropy,
    ) -> Result<(), IngestError> {
        // A window that failed leaves the hold as it was: the line its
        // plan held follows lines that never landed. So does a read cut
        // short, or the lines left of the hold it released would be held
        // anew.
        if self.whole {
            followed.hold_started = hold(store, self.source, plan.hold, inputs.now_ms)?;
        }
        followed.owners_chosen = choose_owners(store, node, &self.tally.chosen, entropy)?;
        followed.observed = record_observed(store, node, seen, &self.said, self.whole, entropy)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests;
