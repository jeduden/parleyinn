//! The appending of a source's windows (REC-03, SEC-05): each window's
//! plan goes to its writers, and moves the ingest position and the
//! consumed-prefix hash with it, before the next window is read.

use std::collections::{BTreeMap, BTreeSet};

use administration::node::Node;
use key::random::Entropy;
use provenance::Classifier;
use record::id::{Address, WriterId};
use store::source::{Span, Zeroed};
use store::{Position, Source, Store};

use super::plan::{Plan, Planner, Read};
use super::{
    Observing, Recorded, Resume, Runs, Seen, as_index, choose_owners, hold, record_observed,
    refused_from, transactions,
};
use crate::prompt::Outcome;
use crate::read;
use crate::survey::Survey;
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
    lines: usize,
    pub(super) by_writer: BTreeMap<WriterId, usize>,
    /// The writers whose last line appended closed no segment.
    open: BTreeSet<WriterId>,
    /// Each prompt line's address, with its `prompt_id` and outcome.
    prompts: Vec<(Address, String, Outcome)>,
    /// Each background-end line's address, with the tool-use id.
    completions: Vec<(Address, String)>,
}

impl<'s> Appending<'s> {
    pub(super) fn new(resume: &'s Resume, survey: &Survey) -> Self {
        Self {
            source: &resume.source,
            from: resume.position.offset,
            number: 0,
            position: Position {
                seen: survey.len,
                ..resume.position.clone()
            },
            hash: Zeroed::new(&resume.source.purged),
            carry: Vec::new(),
            landed: 0,
            lines: as_index(survey.lines.saturating_sub(resume.position.lines)),
            by_writer: BTreeMap::new(),
            open: BTreeSet::new(),
            prompts: Vec::new(),
            completions: Vec::new(),
        }
    }

    /// Plans and appends each window of `survey` until a line is held,
    /// then closes the segments left open and moves the position to where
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
        for window in survey.windows()? {
            let (base, text) = window?;
            let lines = read::lines_at(&text, base);
            let consumed = lines.partition_point(|l| l.offset < self.from);
            let prefix = as_index(self.from.saturating_sub(base)).min(text.len());
            self.hash.update(&text.as_bytes()[..prefix]);
            // The lines read before, replayed, so a result finds its call.
            for line in &lines[..consumed] {
                planning.classifier.line(line.text);
            }
            planning.planner.plan(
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
            self.window(
                store,
                (base, text.as_bytes()),
                planning.plan,
                observing,
                entropy,
            )?;
            if planning.plan.hold {
                break;
            }
        }
        for writer in &self.open {
            store.close_segment(*writer)?;
        }
        store.advance(self.source.id, &self.position)?;
        observing.flush(store, Some(self.position.offset), entropy)
    }

    /// Appends what `plan` holds of the window `bytes`, which start at
    /// `base`, to its writers a transaction at a time, each moving the
    /// source's position past the lines it covers, and takes the events
    /// out of the plan. A transaction holds one writer's run of
    /// consecutive lines, at most a batch. Live, each hook observation
    /// goes to the main run's run seat in a transaction of its own, before
    /// the first line its hook fired before (REC-13, REC-19).
    fn window(
        &mut self,
        store: &mut Store,
        (base, bytes): (u64, &[u8]),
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
        let closes: Vec<bool> = plan.ends.iter().map(|(_, end, _)| *end).collect();
        let mut addresses = Vec::with_capacity(plan.events.len());
        let starts = observing.breaks(&plan.places);
        for range in transactions(&plan.ends, &starts) {
            let (writer, end_of_segment, end) = plan.ends[range.end - 1];
            let first = plan.places[range.start].offset;
            let from = self.position.offset;
            observing.flush(store, Some(first), entropy)?;
            self.consume(base, bytes, end, plan.places[range.end - 1].line);
            let appended = store.append_lines_refusing(
                writer,
                &plan.events[range.clone()],
                &plan.places[range.clone()],
                &closes[range.clone()],
                self.source.id,
                &self.position,
                refused_from(&plan.refused_places, from, end),
            );
            addresses.extend(appended.map_err(|source| IngestError::Partial {
                writer,
                landed: self.landed,
                lines: self.lines,
                source,
            })?);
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
            self.consume(base, bytes, end, line);
            let refused = refused_from(&plan.refused_places, tail, u64::MAX);
            store.advance_refusing(self.source.id, &self.position, refused)?;
        }
        self.keep(plan, &addresses);
        let rest = as_index(self.position.offset.saturating_sub(base));
        self.carry
            .extend_from_slice(bytes.get(rest..).unwrap_or_default());

        Ok(())
    }

    /// Moves the position to `end`, just past line `line` of the window
    /// `bytes` at `base`: from the position, so a line refused before is
    /// part of the prefix.
    fn consume(&mut self, base: u64, bytes: &[u8], end: u64, line: u64) {
        self.hash.update(&std::mem::take(&mut self.carry));
        let range = as_index(self.position.offset.saturating_sub(base))..as_index(end - base);
        self.hash.update(bytes.get(range).unwrap_or_default());
        self.position = Position {
            offset: end,
            prefix: self.hash.digest(),
            lines: line,
            seen: self.position.seen,
        };
    }

    /// Takes the appended lines out of `plan`, keeping by address what
    /// they say in the device seat.
    fn keep(&mut self, plan: &mut Plan, addresses: &[Address]) {
        let at = |index: usize| addresses.get(index).copied();
        self.prompts.extend(
            plan.prompts
                .drain(..)
                .filter_map(|(i, id, outcome)| Some((at(i)?, id, outcome))),
        );
        self.completions.extend(
            plan.completions
                .drain(..)
                .filter_map(|(i, id)| Some((at(i)?, id))),
        );
        plan.events.clear();
        plan.places.clear();
        plan.ends.clear();
        plan.refused_places.clear();
        plan.refused_to = None;
    }

    /// Marks the hold `plan` left, and records in the device seat what the
    /// appended lines say; whether a hold began, how many repeat owners
    /// were chosen, and what else was recorded.
    pub(super) fn say(
        &self,
        store: &mut Store,
        node: &Node,
        seen: &Seen<'_>,
        plan: &Plan,
        inputs: &Inputs,
        entropy: &mut dyn Entropy,
    ) -> Result<(bool, usize, Recorded), IngestError> {
        let hold_started = hold(store, self.source, plan.hold, inputs.now_ms)?;
        let owners_chosen = choose_owners(store, node, &plan.chosen, entropy)?;
        let recorded =
            record_observed(store, node, seen, &self.prompts, &self.completions, entropy)?;

        Ok((hold_started, owners_chosen, recorded))
    }
}
