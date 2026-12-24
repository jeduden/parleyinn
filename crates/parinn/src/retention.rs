//! Retention policies at the node (REC-15 in part, SEC-22): while a
//! retention policy is set, `parinn ingest` records a time mark when one
//! is due and purges the ranges the policies have aged out, as the
//! node's own purge, each audited and counted naming its policy. It
//! never fails the ingest that ran it (I9): a failure is audited,
//! counted and tried again by the next.

use administration::node::Node;
use administration::purge::Done;
use administration::retention::{self, Applied, Policy};
use audit::entry::{Counter, Kind, Occurrence};
use configuration::resolve::Settings;
use configuration::value::Value;
use key::random::Entropy;
use record::event::Provenance;
use record::id::RoomId;
use store::Store;

use crate::Context;
use crate::purge::{audit_refusals, audit_residue, audit_unread, range_of};

/// The retention policies `settings` holds, by key. A key that does not
/// read as a room and a provenance class holds none.
pub(crate) fn policies(settings: &Settings) -> Vec<Policy> {
    settings
        .iter()
        .filter_map(|(key, value)| policy(key.name(), value))
        .collect()
}

/// The policy the key `name` sets to `value`, if it is one.
fn policy(name: &str, value: &Value) -> Option<Policy> {
    let parts: Vec<&str> = name.splitn(3, '.').collect();
    let ["retention_policy", room, class] = parts[..] else {
        return None;
    };
    let Value::Integer(days) = value else {
        return None;
    };
    let room = if room == "*" {
        None
    } else {
        Some(RoomId::parse(room).ok()?)
    };

    Some(Policy {
        key: name.to_owned(),
        room,
        class: Provenance::parse(class)?,
        days: u64::try_from(*days).ok()?,
    })
}

/// Applies the retention policies of `settings` in the home `store`
/// belongs to, auditing what came of it.
pub(crate) fn apply(
    ctx: &Context,
    store: &mut Store,
    node: &Node,
    settings: &Settings,
    entropy: &mut dyn Entropy,
) {
    let policies = policies(settings);
    let applied = retention::apply(store, node, &policies, (ctx.clock)(), entropy);
    applied.map_or_else(|e| failed(ctx, &e), |applied| audit(ctx, &applied));
    // Whatever the outcome: a purge that stands may have left a source
    // it could not confirm (SEC-31).
    crate::purge::audit_unconfirmed(ctx, store);
}

/// Audits and counts a failure to apply the policies: the store, the
/// home or the random source failed; the next ingest tries again
/// (SEC-22, I6).
pub(crate) fn failed(ctx: &Context, cause: &dyn std::fmt::Display) {
    crate::logged("apply the retention policies", Err::<(), _>(cause));
    let occurrence = Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::RetentionFailed,
        operation: "retention",
        detail: "the retention policies could not be applied: the store or the random source failed",
    };
    crate::logged("audit a retention failure", ctx.audit(&occurrence));
}

/// Applies the policies in the store and node `opened` gave, or audits
/// and counts that it gave none.
pub(crate) fn apply_opened(
    ctx: &Context,
    opened: Result<(Store, Node), String>,
    settings: &Settings,
    entropy: &mut dyn Entropy,
) {
    match opened {
        Ok((store, node)) => {
            // A purge recomputes each source's prefix hash over its
            // transcript (SEC-31).
            let mut store = store.with_transcripts(ingest::read::transcript);
            apply(ctx, &mut store, &node, settings, entropy);
        }
        Err(e) => failed(ctx, &e),
    }
}

/// Audits each range purged and each refused (SEC-22, ADM-07, I6).
fn audit(ctx: &Context, applied: &Applied) {
    if let Some(done) = &applied.purged {
        audit_purged(ctx, done);
    }
    for (_, refusals) in &applied.refused {
        audit_refusals(ctx, refusals);
    }
}

/// Audits each range the policies purged, those of the copies too, by
/// the policy its tombstone names, and what the purge could not read or
/// clear.
fn audit_purged(ctx: &Context, done: &Done) {
    for plan in &done.plans {
        let occurrence = Occurrence::Purged {
            scope: &range_of(plan),
            reason: "retention",
            by: "retention policy",
            behind: plan.tombstone.policy.as_deref().unwrap_or_default(),
            selected: None,
            counter: Some(Counter::RetentionPurged),
        };
        crate::logged("audit a retention purge", ctx.audit(&occurrence));
    }
    audit_unread(ctx, done.unread);
    if !done.finished.vacuumed {
        audit_residue(ctx);
    }
}

#[cfg(test)]
mod tests;
