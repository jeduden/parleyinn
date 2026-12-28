//! What an ingest finds of the lines it reads, line by line. Its report
//! counts what it found up to the last line it recorded, so an ingest
//! cut short part way reports that much, and the read that goes on from
//! there the rest: each finding once (I6). The lines are those of one
//! window (SEC-05), whose findings are added up before the next.

use std::collections::BTreeSet;
use std::ops::Range;

use record::id::WriterId;
use redaction::rule_names::RuleNames;

/// Something found of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Found {
    /// Refused: its `uuid` names a purged event (REC-04).
    Refused,
    /// Refused: its recall result names a purged event (SEC-31).
    RecallResultRefused,
    /// Recorded though it names a purged event, as it is no recall result
    /// of it: it may hold a copy (SEC-31).
    PossibleCopy,
    /// Recorded with no kept `uuid` and the byte length of a purged line
    /// kept without one: unchecked against purged lines (REC-07).
    Unchecked,
    /// Recorded as its own event though another transcript's repeats it
    /// (REC-04).
    WitnessedRepeat,
    /// Released from a hold into its own run's writer.
    Released,
    /// Recorded as a repeat reference.
    Reference,
    /// The owner of the line it repeats and the run that repeats it, no
    /// fork observation having chosen that owner.
    Chosen(WriterId, WriterId),
    /// It repeats a `uuid` with other content.
    Conflict,
    /// The rules of the redactions made in it.
    Redactions(RuleNames),
    /// Its redaction scan limit was reached (I9).
    ScanLimited,
    /// Stored as an `unparsed` event (REC-05).
    Unparsed,
    /// What an audit entry says of its format drift (REC-26).
    Drift(String),
}

/// How often each was found.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Tally {
    pub(super) refused: usize,
    pub(super) recall_results_refused: usize,
    /// How many events were planned before each line that may hold a
    /// copy: the index of its own event in the window.
    pub(super) possible_copies: Vec<usize>,
    pub(super) unchecked: usize,
    pub(super) witnessed_repeats: usize,
    pub(super) released: usize,
    pub(super) references: usize,
    pub(super) conflicts: usize,
    pub(super) redactions: RuleNames,
    pub(super) scan_limited: usize,
    pub(super) unparsed: usize,
    pub(super) drifts: Vec<String>,
}

impl Tally {
    /// Counts `found` of a line planned after `before` events.
    fn add(&mut self, before: usize, found: Found) {
        match found {
            Found::Refused => self.refused += 1,
            Found::RecallResultRefused => self.recall_results_refused += 1,
            Found::PossibleCopy => self.possible_copies.push(before),
            Found::Unchecked => self.unchecked += 1,
            Found::WitnessedRepeat => self.witnessed_repeats += 1,
            Found::Released => self.released += 1,
            Found::Reference => self.references += 1,
            // Counted as its event is recorded, with the line.
            Found::Chosen(..) => {}
            Found::Conflict => self.conflicts += 1,
            Found::Redactions(rules) => self.redactions.append(rules),
            Found::ScanLimited => self.scan_limited += 1,
            Found::Unparsed => self.unparsed += 1,
            Found::Drift(said) => self.drifts.push(said),
        }
    }
}

/// Those of `items` whose event, by the index `at` gives, is in `events`.
/// The items are in the order of their lines, so each transaction reads
/// only its own, however many a window holds (NFR-04).
pub(super) fn within<'i, T>(
    items: &'i [T],
    events: &Range<usize>,
    at: impl Fn(&T) -> usize,
) -> &'i [T] {
    let start = items.partition_point(|item| at(item) < events.start);
    let end = items.partition_point(|item| at(item) < events.end);

    &items[start..end]
}

/// What was found, each beside how many events were planned before its
/// line.
#[derive(Debug, Default)]
pub(super) struct Findings(Vec<(usize, Found)>);

impl Findings {
    /// Adds `found` of a line planned after `before` events.
    pub(super) fn add(&mut self, before: usize, found: Found) {
        self.0.push((before, found));
    }

    /// The repeat owners chosen for the lines of the planned `events`, each
    /// with the run that repeats its line.
    pub(super) fn chosen(&self, events: &Range<usize>) -> BTreeSet<(WriterId, WriterId)> {
        within(&self.0, events, |(before, _)| *before)
            .iter()
            .filter_map(|(_, found)| match found {
                Found::Chosen(owner, repeating) => Some((*owner, *repeating)),
                _ => None,
            })
            .collect()
    }

    /// Adds to `tally` what was found of the lines the ingest passed:
    /// every one, or, with `landed`, those up to the last of the `landed`
    /// events it recorded before it was cut short.
    pub(super) fn tally(self, landed: Option<usize>, tally: &mut Tally) {
        for (before, found) in self.0 {
            if landed.is_none_or(|landed| before < landed) {
                tally.add(before, found);
            }
        }
    }
}

#[cfg(test)]
mod tests;
