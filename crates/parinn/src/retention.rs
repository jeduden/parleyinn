//! Retention policies at the node (REC-15 in part, SEC-22): while a
//! retention policy is set, `parinn ingest` records a time mark when one
//! is due and purges the ranges the policies have aged out, as the
//! node's own purge, each audited and counted naming its policy. It
//! never fails the ingest that ran it (I9): a failure is audited,
//! counted and tried again by the next.

use std::io::Write;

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
use crate::purge::erased::{self, Behind};
use crate::purge::{audit_refusals, audit_residue};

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
    stderr: &mut dyn Write,
) {
    let policies = policies(settings);
    let mut applied = Applied::default();
    let outcome = retention::apply(store, node, &policies, (ctx.clock)(), entropy, &mut applied);
    // Whatever the outcome: a range refused before a failure stays
    // refused (ADM-07).
    audit(ctx, &applied);
    // A backup holds no prompt commitment, so only an event's is named.
    if applied.purged.as_ref().is_some_and(|done| done.erased > 0) {
        crate::purge::backups::warn(ctx, stderr);
    }
    if let Err(e) = outcome {
        failed(ctx, &e);
    }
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
    stderr: &mut dyn Write,
) {
    match opened {
        Ok((store, node)) => {
            // A purge recomputes each source's prefix hash over its
            // transcript (SEC-31).
            let mut store = store.with_transcripts(ingest::read::prefix_digests);
            apply(ctx, &mut store, &node, settings, entropy, stderr);
        }
        Err(e) => failed(ctx, &e),
    }
}

/// Audits each range purged and each refused (SEC-22, ADM-07, I6).
fn audit(ctx: &Context, applied: &Applied) {
    if let Some(done) = &applied.purged {
        audit_purged(ctx, done, &applied.behind);
    }
    for (_, refusals) in &applied.refused {
        audit_refusals(ctx, refusals);
    }
}

/// Audits what the purge under `policies`, their settings keys, erased,
/// and what it could not read or clear.
fn audit_purged(ctx: &Context, done: &Done, policies: &[String]) {
    let names: Vec<&str> = policies.iter().map(String::as_str).collect();
    let behind = Behind {
        reason: "retention",
        by: "retention policy",
        names: &names,
        scope: None,
        counter: Some(Counter::RetentionPurged),
    };
    crate::logged("audit a retention purge", erased::audit(ctx, done, &behind));
    if let Some(cause) = &done.finish_failure {
        crate::logged("finish a retention purge", Err::<(), _>(cause));
    }
    if !done.finished.vacuumed {
        audit_residue(ctx);
    }
}

#[cfg(test)]
mod tests;
