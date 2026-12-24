//! The check that every writer's segments tile its log (REC-19).

use record::id::WriterId;
use store::Segment;

use super::VerifyError;

/// Checks that `writer`'s `segments`, in seq order, tile its log of
/// `len` events: each starts where the one before it ended, the last
/// ends at its newest event, and only the last may be open.
pub(super) fn tile(writer: WriterId, segments: &[Segment], len: u64) -> Result<(), VerifyError> {
    let fail = |reason: String| VerifyError::Segments { writer, reason };
    let mut next = 1;
    for (i, s) in segments.iter().enumerate() {
        let first = s.first.get();
        if first < next {
            return Err(fail(format!(
                "the segment from seq {first} overlaps the one before it"
            )));
        }
        if first > next {
            return Err(fail(format!("no segment holds seq {next}")));
        }
        if !s.closed && i + 1 < segments.len() {
            return Err(fail(format!(
                "the segment from seq {first} is open, though a later one follows it"
            )));
        }
        if s.last.get() > len {
            return Err(fail(format!(
                "a segment runs past its newest event, seq {len}"
            )));
        }
        next = s.last.get() + 1;
    }
    if next <= len {
        return Err(fail(format!("no segment holds seq {next}")));
    }

    Ok(())
}
