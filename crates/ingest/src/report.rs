//! What an ingest recorded, and the counts its caller audits (I6).

use record::id::{Address, RoomId, SeatId, WriterId};
use redaction::rule_names::RuleNames;

use crate::IngestError;

/// One run an ingest read lines of (REC-02).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReport {
    /// Its ingest seat's writer.
    pub writer: WriterId,
    pub seat: SeatId,
    /// The harness's agent id; none for a harness session's main run.
    pub agent_id: Option<String>,
    /// The run its parent link ties a subagent's run to: the main run of
    /// its harness session, when that is known.
    pub parent: Option<WriterId>,
    /// How many events this ingest appended to it.
    pub events: usize,
}

/// A transcript of the directory an ingest could not read while it
/// learned which `uuid`s the directory's other transcripts hold, so a
/// repeated line may have been recorded as its own (I6, I9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadSource {
    /// Its file name without the extension, redacted as a line is; the
    /// directory's own name when the directory could not be listed.
    pub name: String,
    /// Why, with each cause behind it.
    pub why: String,
}

/// What one ingest recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ingested {
    /// The writer of the transcript's own run: that of its first entry.
    pub writer: WriterId,
    pub seat: SeatId,
    /// The personal room its runs' seats are in.
    pub room: RoomId,
    /// Each run this ingest appended to, the transcript's own first.
    pub runs: Vec<RunReport>,
    /// How many events it appended, repeat references among them.
    pub events: usize,
    /// The transcript generation it read (REC-07).
    pub generation: u64,
    /// Whether it started that generation over an earlier one.
    pub new_generation: bool,
    /// Whether an ingest marker now holds repeated lines (REC-04).
    pub held: bool,
    /// Whether that hold began with this ingest.
    pub hold_started: bool,
    /// Whether it stopped with lines left to read, its caller's deadline
    /// past: the next ingest goes on from there.
    pub cut: bool,
    /// How many lines a hold released into their own run's writer.
    pub released: usize,
    /// How many repeat references it recorded.
    pub references: usize,
    /// How many lines repeat a `uuid` with other content.
    pub conflicts: usize,
    /// How many repeat owner events it recorded in the device seat.
    pub owners_chosen: usize,
    /// The rule of each redaction made, line by line.
    pub redactions: RuleNames,
    /// How many lines' redaction scan limit was reached before the text
    /// beside the last match was scanned again, so a secret that match
    /// hid may stand in the record (SEC-08, I9); no redaction is
    /// counted for it.
    pub scan_limited: usize,
    /// How many lines it stored as `unparsed` events (REC-05).
    pub unparsed: usize,
    /// What an audit entry says of each format drift (REC-26), line by
    /// line: plain names only, each passed through the redactor.
    pub drifts: Vec<String>,
    /// The transcript's path redacted the way its lines were, the
    /// harness account identifiers it taught among the rules: the path
    /// as it may be logged (SEC-08).
    pub redacted_path: String,
    /// The transcript's file name without its extension, redacted the
    /// same way: what an audit entry names it by.
    pub name: String,
    /// How many hook observations it appended (REC-19).
    pub observations: usize,
    /// How many prompt lines matched their prompt commitment (PRV-08).
    pub matched: usize,
    /// How many prompt lines carried a `prompt_id` already used up.
    pub prompt_conflicts: usize,
    /// How many matched prompt lines' hook handlers found no attended
    /// mark in deployment mode `interactive` (PRV-04).
    pub not_attended: usize,
    /// How many witnessed lines repeating another transcript's event
    /// were recorded as their own, never repeat references (REC-04).
    pub witnessed_repeats: usize,
    /// The transcripts of the directory it could not read to learn their
    /// `uuid`s (I6): the caller counts and audits each; the ingest went
    /// on without them.
    pub unread_sources: Vec<UnreadSource>,
    /// How many lines were refused, their `uuid` naming a purged event
    /// (REC-04).
    pub refused: usize,
    /// How many lines were refused, their recall result naming a purged
    /// event (SEC-31).
    pub recall_results_refused: usize,
    /// The events it recorded that may hold a copy of a purged one: an
    /// envelope in each names it, and none is its recall result (SEC-31).
    /// The caller audits each, for a principal to purge by its address.
    pub possible_copies: Vec<Address>,
    /// How many lines were recorded with no kept `uuid` and the byte
    /// length of a purged line kept without one, so unchecked against
    /// purged lines (REC-07): the caller audits each.
    pub unchecked: usize,
    /// The events the search index leaves out that no ingest has
    /// reported yet (REC-11, I6): the caller audits each, then notes it
    /// with `Store::mark_search_index_gaps_reported`.
    pub index_gaps: Vec<store::IndexGap>,
    /// Why the lookup of `index_gaps` failed, when it did: the ingest
    /// recorded its events all the same, and the caller counts and says
    /// the failure (I6).
    pub index_gaps_unread: Option<String>,
    /// How many times it began to read the source again, because another
    /// ingest or a purge moved the ingest position first, or the source
    /// changed meanwhile: no line of it was lost (I6).
    pub read_again: usize,
}

impl Ingested {
    /// How many lines it passed for good: each it recorded or refused.
    fn passed(&self) -> usize {
        self.events + self.refused + self.recall_results_refused
    }

    /// This report of the read that went on where the one `earlier`
    /// reports was cut short, with what that one recorded: one report of
    /// both.
    #[must_use]
    pub(crate) fn after(mut self, earlier: Self) -> Self {
        // Every field is named, so a new one says here how it joins. The
        // later read knows the source, its hold, what is left of it and
        // the search index as they stand now; a lookup the earlier one
        // failed is counted.
        let Self {
            writer: _,
            seat: _,
            room: _,
            runs,
            events,
            generation: _,
            new_generation,
            held: _,
            hold_started,
            cut: _,
            released,
            references,
            conflicts,
            owners_chosen,
            mut redactions,
            scan_limited,
            unparsed,
            drifts,
            redacted_path: _,
            name: _,
            observations,
            matched,
            prompt_conflicts,
            not_attended,
            witnessed_repeats,
            unread_sources,
            refused,
            recall_results_refused,
            possible_copies,
            unchecked,
            index_gaps: _,
            index_gaps_unread,
            // Set once, when the last read is done.
            read_again: _,
        } = earlier;
        for run in runs {
            match self.runs.iter_mut().find(|r| r.writer == run.writer) {
                Some(same) => same.events += run.events,
                None => self.runs.push(run),
            }
        }
        // Both reads looked for the same transcripts.
        for unread in unread_sources {
            if !self.unread_sources.contains(&unread) {
                self.unread_sources.push(unread);
            }
        }
        self.events += events;
        self.new_generation |= new_generation;
        self.hold_started |= hold_started;
        self.released += released;
        self.references += references;
        self.conflicts += conflicts;
        self.owners_chosen += owners_chosen;
        redactions.append(std::mem::take(&mut self.redactions));
        self.redactions = redactions;
        self.scan_limited += scan_limited;
        self.unparsed += unparsed;
        self.drifts.splice(..0, drifts);
        self.observations += observations;
        self.matched += matched;
        self.prompt_conflicts += prompt_conflicts;
        self.not_attended += not_attended;
        self.witnessed_repeats += witnessed_repeats;
        self.refused += refused;
        self.recall_results_refused += recall_results_refused;
        self.possible_copies.splice(..0, possible_copies);
        self.unchecked += unchecked;
        self.index_gaps_unread = match (index_gaps_unread, self.index_gaps_unread) {
            (Some(earlier), Some(later)) if earlier != later => Some(format!("{earlier}; {later}")),
            (earlier, later) => later.or(earlier),
        };

        self
    }
}

/// What came of an ingest that recorded what `report` counts of the
/// `lines` lines it read: that report, or, beside it, the first of
/// `failures` as what stopped it, and each other as what failed of what
/// follows from the recorded lines (I6).
pub(crate) fn ended(
    report: Ingested,
    lines: usize,
    failures: Vec<IngestError>,
) -> Result<Ingested, IngestError> {
    let mut failures = failures.into_iter();
    match failures.next() {
        None => Ok(report),
        Some(source) => Err(IngestError::Partial {
            report: Box::new(report),
            lines,
            source: Box::new(source),
            follow_failures: failures.collect(),
        }),
    }
}

/// What came of an ingest, `read`, that began to read its source again
/// `times` times: whatever it reports says so (I6).
pub(crate) fn read_again(
    mut read: Result<Ingested, IngestError>,
    times: usize,
) -> Result<Ingested, IngestError> {
    match &mut read {
        Ok(report) => report.read_again = times,
        Err(IngestError::Partial { report, .. }) => report.read_again = times,
        Err(_) => {}
    }

    read
}

/// What a read of a transcript source recorded before it was cut short,
/// by another ingest or a purge that moved its ingest position: the next
/// read goes on from there, so what cut it is no failure, and the ingest
/// counts it as read again.
pub(crate) struct Cut {
    report: Box<Ingested>,
    /// How many lines it had read.
    lines: usize,
}

impl Cut {
    /// What the read `failed` ended recorded, if it began to record.
    /// `ingest_with` reads again, and so asks this, only where the
    /// moved position is all that failed
    /// ([`IngestError::position_moved`]): any other failure is returned
    /// with what it recorded, and none is dropped here (I6).
    pub(crate) fn of(failed: IngestError) -> Option<Self> {
        match failed {
            IngestError::Partial { report, lines, .. } => Some(Self { report, lines }),
            _ => None,
        }
    }
}

/// What came of `read`, which went on where `cut` was cut short: a
/// report of both, or a failure that reports what either recorded (I6).
pub(crate) fn joined(
    cut: Option<Cut>,
    read: Result<Ingested, IngestError>,
) -> Result<Ingested, IngestError> {
    let Some(Cut {
        report: earlier,
        lines,
    }) = cut
    else {
        return read;
    };
    match read {
        Ok(report) => Ok(report.after(*earlier)),
        Err(IngestError::Partial {
            report,
            lines: rest,
            source,
            follow_failures,
        }) => Err(IngestError::Partial {
            // The later read took up the lines the earlier one had not
            // passed, and none that it had.
            lines: earlier.passed() + rest,
            report: Box::new(report.after(*earlier)),
            source,
            follow_failures,
        }),
        Err(source) => Err(IngestError::Partial {
            report: earlier,
            lines,
            source: Box::new(source),
            follow_failures: Vec::new(),
        }),
    }
}

#[cfg(test)]
mod tests;
