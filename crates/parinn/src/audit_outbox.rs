//! Writes the audit entries principal acts owe to the audit log (OPS-07).
//! An act and what it owes are recorded in one transaction; the command
//! that took the act then writes the entry, and where a crash or an audit
//! log that takes no entry stops it, the next command that takes an act,
//! ingests or rebuilds does. The log takes each entry once: one it holds
//! already, as after a kill before the store struck it off, is not
//! written again.

use administration::act::Act;
use audit::entry::{Chosen, Erased, Occurrence};
use store::{Owed, Owing, Store, StoreError};

use crate::Context;

/// The entry `act`, taken by `operation`, owes the audit log: what it did
/// in fixed text, never what it holds (SEC-31).
pub(crate) fn owing(operation: &'static str, act: &Act) -> Owing {
    Owing {
        operation: operation.to_owned(),
        detail: what_it_did(act).to_owned(),
        range: None,
        count: None,
        selected: None,
        copy: false,
    }
}

/// What the audit log says `act` did.
pub(crate) fn what_it_did(act: &Act) -> &'static str {
    match act {
        Act::CounterAck { .. } => "counters acknowledged",
        Act::ConfigurationAccept { .. } => "configuration accepted",
        Act::RiskAcceptanceRecord { .. } => "residual risks accepted",
        Act::RiskAcceptanceWithdraw => "risk acceptance withdrawn",
        Act::RepositoryBind { .. } => "repository identity bound",
        Act::QuarantineAdd { .. } => "quarantine added",
        Act::QuarantineRelease { .. } => "quarantine released",
        Act::Purge { .. } => "content purged",
        Act::BackupRestore { .. } => "backup restore made",
        Act::IngestPath { .. } => "transcript path named",
        Act::PinAdd { .. } => "pin added",
        Act::PinEdit { .. } => "pin edited",
        Act::PinUnpin { .. } | Act::VerdictUnpin { .. } => "pin unpinned",
        Act::CaptureOff => "capture turned off",
        Act::JoinAsk { .. } => "join of a run asked for",
        Act::CaptureOn => "capture turned on",
    }
}

/// Writes every entry `store` owes to the audit log, oldest first, and
/// strikes each off once the log holds it. The first that fails stops it,
/// and it and those after it stay owed.
///
/// # Errors
///
/// Fails when the store cannot be read or the audit log takes no entry.
pub(crate) fn settle(ctx: &Context, store: &mut Store) -> Result<(), Box<dyn std::error::Error>> {
    for owed in store.owed()? {
        write(ctx, &owed)?;
        store.strike_off(&owed)?;
    }

    Ok(())
}

/// Writes the entry `owed` to the audit log, unless it holds it.
fn write(ctx: &Context, owed: &Owed) -> Result<(), Box<dyn std::error::Error>> {
    let entry = &owed.entry;
    let act = owed.act.to_string();
    let what = &entry.detail;
    let erased = match (&entry.range, entry.count) {
        (Some(range), _) => Some(Erased::Range(range)),
        (None, Some(count)) => Some(Erased::Count { count, what }),
        (None, None) => None,
    };
    let occurrence = match erased {
        Some(what) => Occurrence::Purged {
            what,
            reason: "purged",
            by: "principal act",
            behind: &[&act],
            act: Some(owed.act),
            chosen: match (entry.copy, entry.selected.as_deref()) {
                (true, scope) => Some(Chosen::Copy(scope)),
                (false, scope) => scope.map(Chosen::Scope),
            },
            counter: None,
        },
        None => Occurrence::PrincipalAct {
            act: owed.act,
            operation: &entry.operation,
            detail: what,
        },
    };

    ctx.audit_once(&occurrence)
}

/// What `parinn doctor` says of the principal acts at `owing`, whose audit
/// entries are still owed: every one by address; none when there are none.
pub(crate) fn finding(owing: &[String]) -> Option<String> {
    let owed = match owing.len() {
        0 => return None,
        1 => "1 principal act is still owed its audit entry".to_owned(),
        n => format!("{n} principal acts are still owed their audit entry"),
    };

    Some(format!(
        "{owed}, which the next command that takes an act, `parinn ingest` or `parinn rebuild` \
         writes: {}",
        owing.join(", ")
    ))
}

/// The acts `store` still owes an audit entry, each once, oldest first.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub(crate) fn acts(store: &Store) -> Result<Vec<String>, StoreError> {
    let mut acts: Vec<String> = Vec::new();
    for owed in store.owed()? {
        let act = owed.act.to_string();
        if !acts.contains(&act) {
            acts.push(act);
        }
    }

    Ok(acts)
}

#[cfg(test)]
mod tests;
