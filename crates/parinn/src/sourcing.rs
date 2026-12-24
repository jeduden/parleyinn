//! What an ingest found of its transcript source, audited (REC-04,
//! REC-07).

use std::io::Write;

use audit::entry::{Counter, Kind, Occurrence};

use crate::Context;

/// The entry counting a transcript beside the source that an ingest of
/// `operation` could not read to learn its `uuid`s (REC-04, I6).
pub(crate) fn unread_occurrence<'a>(operation: &'static str, name: &'a str) -> Occurrence<'a> {
    Occurrence::Keyed {
        kind: Kind::Failed,
        counter: Counter::IngestSourceUnread,
        operation,
        detail: "a transcript beside the source could not be read for its `uuid`s, so a repeated line may be recorded as its own event; unread:",
        key: name,
    }
}

/// Audits, once each, the sibling transcripts an ingest could not read.
fn audit_unread(ctx: &Context, ingested: &ingest::Ingested, stderr: &mut dyn Write) {
    for unread in &ingested.unread_sources {
        let why = unread.why.as_str();
        tracing::warn!(error = why, "read a sibling transcript");
        if let Err(e) = ctx.audit(&unread_occurrence("ingest", &unread.name)) {
            let _ = writeln!(stderr, "parinn ingest: audit the transcript source: {e}");
        }
    }
}

/// Audits what an ingest found of its transcript source, one entry
/// each, naming the source by its redacted name: a new transcript
/// generation (REC-07); each line repeating a `uuid` with other
/// content, each repeat owner no fork observation chose, a hold begun,
/// each line released from one and each refused for naming a purged
/// event (REC-04).
pub(super) fn audit(ctx: &Context, ingested: &ingest::Ingested, stderr: &mut dyn Write) {
    let keyed = |kind, counter, detail| Occurrence::Keyed {
        kind,
        counter,
        operation: "ingest",
        detail,
        key: &ingested.name,
    };
    let occurrences = [
        (
            usize::from(ingested.new_generation),
            keyed(
                Kind::Truncated,
                Counter::NewTranscriptGeneration,
                "new transcript generation of",
            ),
        ),
        (
            ingested.conflicts,
            keyed(
                Kind::Rejected,
                Counter::RepeatConflicts,
                "repeated uuid with other content, recorded as its own event, in",
            ),
        ),
        (
            ingested.owners_chosen,
            keyed(
                Kind::Coalesced,
                Counter::RepeatOwnerChosen,
                "repeated lines owned by the run that first recorded them, repeated in",
            ),
        ),
        (
            usize::from(ingested.hold_started),
            keyed(
                Kind::Truncated,
                Counter::RepeatHeld,
                "repeated lines held at an ingest marker in",
            ),
        ),
        (
            ingested.released,
            keyed(
                Kind::TimedOut,
                Counter::RepeatReleased,
                "repeated line released into its own run in",
            ),
        ),
    ];
    audit_unread(ctx, ingested, stderr);
    for (times, occurrence) in occurrences.iter().chain(&purged_lines(ingested)) {
        for _ in 0..*times {
            if let Err(e) = ctx.audit(occurrence) {
                let _ = writeln!(stderr, "parinn ingest: audit the transcript source: {e}");
            }
        }
    }
}

/// How often each line refused for a purged event, or recorded
/// unchecked against purged lines, is audited, and as what (REC-04,
/// REC-07, SEC-31).
fn purged_lines(ingested: &ingest::Ingested) -> [(usize, Occurrence<'_>); 3] {
    let keyed = |kind, counter, detail| Occurrence::Keyed {
        kind,
        counter,
        operation: "ingest",
        detail,
        key: &ingested.name,
    };

    [
        (
            ingested.refused,
            keyed(
                Kind::Rejected,
                Counter::RepeatOfPurgedRefused,
                "refused a repeated line whose `uuid` names a purged event, in",
            ),
        ),
        (
            ingested.recall_results_refused,
            keyed(
                Kind::Rejected,
                Counter::RepeatOfPurgedRefused,
                "refused a line whose recall result names a purged event, in",
            ),
        ),
        (
            ingested.unchecked,
            keyed(
                Kind::Failed,
                Counter::RepeatOfPurgedUnchecked,
                "recorded a line that keeps no `uuid`, unchecked against purged lines, in",
            ),
        ),
    ]
}

#[cfg(test)]
mod tests;
