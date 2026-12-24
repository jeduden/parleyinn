//! What refuses a backup restore, said to the principal and audited and
//! counted under a key of its own (ADM-06, REC-21, I6).

use std::io::Write;

use administration::AdminError;
use administration::backup_restore::Refusal;
use administration::refused_segment::{RefusedSegment, SegmentRefusalReason};
use audit::entry::{Counter, Kind, Occurrence};
use record::chain::Link;
use store::Store;

use super::{OP, said};
use crate::event::inline;
use crate::{Context, EXIT_FAILURE, EXIT_INTEGRITY, forks, refused};

/// Says, audits and counts what refuses a backup restore into `store`
/// whole: each of `causes`, then each of `segments`, among them those with
/// a second event at one seq, as `offered` shows. None of it is recorded,
/// so `parinn verify` reports none of it. Returns the exit code: 3 where a
/// segment is refused, as where the rest is reinstated.
pub(super) fn whole(
    ctx: &Context,
    store: &Store,
    (causes, segments, offered): (&[Refusal], &[RefusedSegment], &[Link]),
    stderr: &mut dyn Write,
) -> Result<u8, AdminError> {
    self::causes(ctx, "refused, and nothing is reinstated", causes, stderr);
    for segment in segments {
        let _ = writeln!(stderr, "  {}", said::segment(segment));
        claimed(ctx, segment, stderr);
    }
    let forks = forks::find(store, offered)?;
    let unaudited = forks::audit_each(&forks, OP, &mut |o| ctx.audit(o).is_ok());
    second_events_unaudited(unaudited, stderr);

    Ok(if segments.is_empty() {
        EXIT_FAILURE
    } else {
        EXIT_INTEGRITY
    })
}

/// Audits and counts `segment` where it is refused as one of a writer of
/// this node. One with a second event at one seq has an entry of its own,
/// as each history brought in from elsewhere has (PEER-10).
pub(super) fn claimed(ctx: &Context, segment: &RefusedSegment, stderr: &mut dyn Write) {
    if segment.reason != SegmentRefusalReason::ClaimsWriterOfThisNode {
        return;
    }
    let of = &segment.segment;
    let occurrence = Occurrence::Keyed {
        kind: Kind::Rejected,
        counter: Counter::SegmentRefused,
        operation: OP,
        detail: "refused a segment that claims a writer of this node, and every later one of \
                 that writer",
        key: &format!("{}:{}-{}", of.writer, of.first, of.last),
    };
    refused(ctx, OP, &occurrence, stderr);
}

/// Says that the audit log took no entry for `unaudited` second events at
/// one seq, if any (I6).
pub(super) fn second_events_unaudited(unaudited: usize, stderr: &mut dyn Write) {
    if unaudited > 0 {
        let _ = writeln!(
            stderr,
            "parinn {OP}: audit the refusal: the audit log took no entry for {unaudited} of \
             the second events at one seq"
        );
    }
}

/// Names each of `causes`, which refuse the whole backup restore, under
/// `heading`, and audits and counts it.
pub(super) fn causes(ctx: &Context, heading: &str, causes: &[Refusal], stderr: &mut dyn Write) {
    let _ = writeln!(stderr, "parinn {OP}: {heading}:");
    for cause in causes {
        let _ = writeln!(stderr, "  {}", inline(&cause.to_string()));
        let occurrence = Occurrence::Keyed {
            kind: Kind::Rejected,
            counter: Counter::BackupRestoreFailed,
            operation: OP,
            detail: cause.detail(),
            key: &cause.key().unwrap_or_default(),
        };
        refused(ctx, OP, &occurrence, stderr);
    }
}

#[cfg(test)]
mod tests;
