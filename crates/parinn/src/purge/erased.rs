//! What a purge erased, as the audit log and the person read it (ADM-07,
//! SEC-31, I6): each range, a copy's named as one, then how many prompt
//! commitments and payload files that no range names, the events that may
//! hold a copy and stay, and how many events it could not read, never
//! content.

use std::num::NonZeroUsize;

use administration::act::Act;
use administration::purge::{Done, Plan};
use audit::entry::{Chosen, Counter, Erased, Kind, Occurrence};
use record::id::Address;
use store::{Beside, Owing};

use super::{OP, SHOWN, listed, range_of};
use crate::{Context, audit_outbox};

/// The entry of `operation` for the event at each of `addresses`, which
/// names a purged event in an envelope and is no recall result of it: it
/// may hold a copy, and was kept (SEC-31, I1, I6).
pub(crate) fn possible_copies<'a>(
    operation: &'static str,
    addresses: &'a [String],
) -> impl Iterator<Item = Occurrence<'a>> {
    addresses.iter().map(move |address| Occurrence::Keyed {
        kind: Kind::Failed,
        counter: Counter::PossibleCopyOfPurgedKept,
        operation,
        detail: "kept an event that names a purged event in an envelope and may hold a copy of it, at",
        key: address,
    })
}

/// Each of `events` as the audit log names it.
pub(crate) fn addresses(events: &[Address]) -> Vec<String> {
    events.iter().map(ToString::to_string).collect()
}

/// What a purge erased in no range, by how many, and what the audit log
/// calls them; none for what it erased none of.
fn counted(beside: Beside) -> impl Iterator<Item = (u64, &'static str)> {
    [
        (beside.prompt_commitments, PROMPT_COMMITMENTS),
        (beside.unreferenced, "payload files no event references"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
}

const PROMPT_COMMITMENTS: &str = "prompt commitments";

/// The audit entries `act` owes for the purge of `plans`, which `scope`
/// selected if the person named none, and of what lies `beside` them: one
/// for each range, and one for each count. An act that erased nothing
/// owes the entry any act does (OPS-07, ADM-07).
pub(super) fn owed(act: &Act, scope: Option<&str>, plans: &[Plan], beside: Beside) -> Vec<Owing> {
    let entry = audit_outbox::owing(OP, act);
    let selected = scope.map(str::to_owned);
    let ranges = plans.iter().map(|plan| Owing {
        range: Some(range_of(plan)),
        copy: plan.copy,
        selected: selected.clone(),
        ..entry.clone()
    });
    let counts = counted(beside).map(|(count, what)| Owing {
        detail: what.to_owned(),
        count: Some(count),
        selected: selected.clone().filter(|_| what == PROMPT_COMMITMENTS),
        ..entry.clone()
    });
    let mut owed: Vec<Owing> = ranges.chain(counts).collect();
    if owed.is_empty() {
        owed.push(entry);
    }

    owed
}

/// The entry for `what`, purged under the retention policies `behind`.
fn by_policies<'a>(
    what: Erased<'a>,
    behind: &'a [&'a str],
    chosen: Option<Chosen<'a>>,
) -> Occurrence<'a> {
    Occurrence::Purged {
        what,
        reason: "retention",
        by: "retention policy",
        behind,
        act: None,
        chosen,
        counter: Some(Counter::RetentionPurged),
    }
}

/// Audits what `done` erased under the retention policies `policies`:
/// each range by the policy its tombstone names, then each count.
///
/// # Errors
///
/// Fails, with the first cause, when the audit log took no note of one.
pub(crate) fn audit_by_policies(
    ctx: &Context,
    done: &Done,
    policies: &[&str],
) -> Result<(), Box<dyn std::error::Error>> {
    let ranges: Vec<_> = done
        .plans
        .iter()
        .map(|plan| {
            let policy = plan.tombstone.policy.as_deref().map(|p| [p]);
            (
                range_of(plan),
                policy,
                plan.copy.then_some(Chosen::Copy(None)),
            )
        })
        .collect();
    let ranges = ranges.iter().map(|(range, policy, copy)| {
        let behind = policy.as_ref().map_or(policies, <[&str; 1]>::as_slice);
        by_policies(Erased::Range(range), behind, *copy)
    });
    let beside = Beside {
        prompt_commitments: done.prompt_commitments,
        unreferenced: done.unreferenced,
    };
    let counts = counted(beside)
        .map(|(count, what)| by_policies(Erased::Count { count, what }, policies, None));
    let entries: Vec<Occurrence<'_>> = ranges.chain(counts).collect();

    ctx.audit_all(&entries)
}

/// Audits what the purge `done` left: each event that may hold a copy,
/// and how many events it could not read (SEC-31, I6).
pub(crate) fn audit_left(ctx: &Context, done: &Done) {
    let addresses = addresses(&done.possible_copies);
    let kept: Vec<Occurrence<'_>> = possible_copies(OP, &addresses).collect();
    crate::logged(
        "audit the events a purge kept that may hold a copy",
        ctx.audit_all(&kept),
    );
    audit_unread(ctx, done.unread);
}

/// `count` like cases, as an audit entry counts them; none for none.
pub(super) fn cases(count: u64) -> Option<NonZeroUsize> {
    NonZeroUsize::new(usize::try_from(count).unwrap_or(usize::MAX))
}

/// Audits and counts that a purge could not read `unread` events to look
/// for a copy of what it purged, or for their prompt ids (SEC-31, I6).
fn audit_unread(ctx: &Context, unread: u64) {
    let Some(count) = cases(unread) else {
        return;
    };
    let occurrence = Occurrence::Counted {
        kind: Kind::Failed,
        counter: Counter::PurgeEventUnread,
        operation: OP,
        count,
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
