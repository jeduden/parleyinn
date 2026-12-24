//! What a purge erased, as the audit log and the person read it (ADM-07,
//! SEC-31, I6): each range, a copy's named as one, then how many prompt
//! commitments and payload files that no range names, the events that may
//! hold a copy and stay, and how many events it could not read, never
//! content.

use administration::purge::Done;
use audit::entry::{Chosen, Counter, Erased, Kind, Occurrence};

use record::id::Address;

use super::{OP, SHOWN, listed, range_of};
use crate::Context;

/// What stands behind a purge, as its audit entries name it.
pub(crate) struct Behind<'a> {
    pub(crate) reason: &'static str,
    pub(crate) by: &'static str,
    /// The address of the principal act, or the settings key of each
    /// retention policy.
    pub(crate) names: &'a [&'a str],
    /// The scope that selected the ranges, when the person named none.
    pub(crate) scope: Option<&'a str>,
    /// The counter its entries feed.
    pub(crate) counter: Option<Counter>,
}

impl<'a> Behind<'a> {
    /// The entry for `what`, `names` standing behind it, `chosen` as it
    /// was.
    fn of(
        &self,
        what: Erased<'a>,
        names: &'a [&'a str],
        chosen: Option<Chosen<'a>>,
    ) -> Occurrence<'a> {
        Occurrence::Purged {
            what,
            reason: self.reason,
            by: self.by,
            behind: names,
            chosen,
            counter: self.counter,
        }
    }
}

/// The entry of `operation` for the event at `address`, which names a
/// purged event in an envelope and is no recall result of it: it may hold
/// a copy, and was kept (SEC-31, I1, I6).
pub(crate) fn possible_copy<'a>(operation: &'static str, address: &'a str) -> Occurrence<'a> {
    Occurrence::Keyed {
        kind: Kind::Failed,
        counter: Counter::PossibleCopyOfPurgedKept,
        operation,
        detail: "kept an event that names a purged event in an envelope and may hold a copy of it, at",
        key: address,
    }
}

/// Audits what `done` erased, `behind` it: one entry for each range, by
/// the policy its tombstone names if any, then one for the prompt
/// commitments and one for the payload files no event references, if
/// there were any. Each is tried whatever became of the one before it.
/// What it left is audited beside that: each event that may hold a copy,
/// and how many events it could not read.
///
/// # Errors
///
/// Fails, with the first cause, when the audit log took no note of one.
pub(crate) fn audit(
    ctx: &Context,
    done: &Done,
    behind: &Behind<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut noted = Ok(());
    let scope = behind.scope.map(Chosen::Scope);
    for plan in &done.plans {
        let range = range_of(plan);
        let policy = plan.tombstone.policy.as_deref().map(|p| [p]);
        let names = policy.as_ref().map_or(behind.names, <[&str; 1]>::as_slice);
        let chosen = if plan.copy { Some(Chosen::Copy) } else { scope };
        let entry = behind.of(Erased::Range(&range), names, chosen);
        noted = noted.and(ctx.audit(&entry).map(drop));
    }
    let beside = [
        (done.prompt_commitments, "prompt commitments", scope),
        (done.unreferenced, "payload files no event references", None),
    ];
    for (count, what, chosen) in beside.into_iter().filter(|(count, _, _)| *count > 0) {
        let entry = behind.of(Erased::Count { count, what }, behind.names, chosen);
        noted = noted.and(ctx.audit(&entry).map(drop));
    }
    for address in &done.possible_copies {
        let kept = ctx.audit(&possible_copy(OP, &address.to_string()));
        crate::logged("audit an event a purge kept that may hold a copy", kept);
    }
    audit_unread(ctx, done.unread);

    noted
}

/// Audits and counts that a purge could not read `unread` events to look
/// for a copy of what it purged, or for their prompt ids (SEC-31, I6).
fn audit_unread(ctx: &Context, unread: u64) {
    if unread == 0 {
        return;
    }
    let occurrence = Occurrence::Counted {
        kind: Kind::Failed,
        counter: Counter::PurgeEventUnread,
        operation: OP,
        count: usize::try_from(unread).unwrap_or(usize::MAX),
        detail: "events a purge could not read to look for a recall result or a prompt id",
    };
    crate::logged("audit a purge's unread events", ctx.audit(&occurrence));
}

/// What `done` did, for a person: `ranges` and `tombstones` as the
/// caller lists them, then what lies in no range.
pub(super) fn said(done: &Done, ranges: &str, tombstones: &str) -> String {
    let mut out = if done.plans.is_empty() {
        "purged no event: the scope holds none left".to_owned()
    } else {
        format!(
            "purged {} events of {ranges}; tombstones {tombstones}",
            done.erased
        )
    };
    let counts = [
        (
            done.copies,
            "of them recall results that held a copy of a purged event",
        ),
        (done.prompt_commitments, "prompt commitments erased"),
        (
            done.unreferenced,
            "payload files removed that no event references, left by a command cut short",
        ),
        (
            done.unread,
            "events could not be read to look for a copy or a prompt id; parinn verify names the first",
        ),
    ];
    for (count, what) in counts.into_iter().filter(|(count, _)| *count > 0) {
        out.push_str(&format!("\n{count} {what}"));
    }
    if let Some(kept) = possible_said(done) {
        out.push_str(&format!("\n{kept}"));
    }

    out
}

/// The events `done` kept that may hold a copy, for a person; none when
/// there are none.
pub(super) fn possible_said(done: &Done) -> Option<String> {
    let ranges = possible_ranges(done);
    let rest = if ranges.len() > SHOWN {
        ", each named in the audit log"
    } else {
        ""
    };

    (!ranges.is_empty()).then(|| {
        format!(
            "kept {} events that name a purged event in an envelope and may hold a copy of it; purge each that does by its range: {}{rest}",
            ranges.len(),
            listed(&ranges)
        )
    })
}

/// Each event `done` kept that may hold a copy, as the range `parinn
/// purge --range` takes.
pub(super) fn possible_ranges(done: &Done) -> Vec<String> {
    let range = |a: &Address| format!("{}:{}-{}", a.writer, a.seq, a.seq);

    done.possible_copies.iter().map(range).collect()
}

#[cfg(test)]
pub(crate) mod tests;
