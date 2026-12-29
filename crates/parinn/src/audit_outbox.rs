//! Writes the audit entries principal acts, and purges under a retention
//! policy (ADM-07), owe to the audit log (OPS-07). An act or a purge and
//! what it owes are recorded in one transaction; the command that took the
//! act or purged then writes the entry, and where a crash or an audit
//! log that takes no entry stops it, the next command that takes an act,
//! ingests or rebuilds does. The log takes each entry once: one it holds
//! already, as after a kill before the store struck it off, is not
//! written again.

use administration::act::Act;
use audit::entry::{Chosen, Counter, Erased, Occurrence};
use store::{Owed, OwedBy, Owing, Store, StoreError};

use crate::Context;

/// What an owed entry says a purge did.
pub(crate) const PURGED: &str = "content purged";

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
        policies: Vec::new(),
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
        Act::Purge { .. } => PURGED,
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
/// strikes them off once the log holds them all. Where that fails, those
/// not struck off stay owed, and the next settling writes none twice.
///
/// # Errors
///
/// Fails when the store cannot be read or the audit log takes no entry.
pub(crate) fn settle(ctx: &Context, store: &mut Store) -> Result<(), Box<dyn std::error::Error>> {
    let owed = store.owed()?;
    if owed.is_empty() {
        return Ok(());
    }
    write(ctx, &owed)?;

    Ok(store.strike_off(&owed)?)
}

/// Writes the entry of each of `owed` to the audit log, unless it holds
/// it.
fn write(ctx: &Context, owed: &[Owed]) -> Result<(), Box<dyn std::error::Error>> {
    let behind: Vec<Vec<String>> = owed.iter().map(behind).collect();
    let behind: Vec<Vec<&str>> = behind
        .iter()
        .map(|names| names.iter().map(String::as_str).collect())
        .collect();
    let occurrences: Vec<Occurrence<'_>> = owed
        .iter()
        .zip(&behind)
        .map(|(owed, behind)| occurrence(owed, behind))
        .collect();

    ctx.audit_all_once(&occurrences)
}

/// What stands behind `owed`, as its entry names it: the act's address, or
/// the settings key of each retention policy.
fn behind(owed: &Owed) -> Vec<String> {
    match owed.by {
        OwedBy::Act(act) => vec![act.to_string()],
        OwedBy::Purge(_) => owed.entry.policies.clone(),
    }
}

/// The occurrence `owed` is to be noted as, with what stands `behind` it.
fn occurrence<'a>(owed: &'a Owed, behind: &'a [&'a str]) -> Occurrence<'a> {
    let entry = &owed.entry;
    let detail = &entry.detail;
    let what = match (&entry.range, entry.count) {
        (Some(range), _) => Erased::Range(range),
        (None, count) => Erased::Count {
            count: count.unwrap_or_default(),
            what: detail,
        },
    };
    let chosen = match (entry.copy, entry.selected.as_deref()) {
        (true, scope) => Some(Chosen::Copy(scope)),
        (false, scope) => scope.map(Chosen::Scope),
    };
    match owed.by {
        OwedBy::Act(act) if entry.range.is_none() && entry.count.is_none() => {
            Occurrence::PrincipalAct {
                act,
                operation: &entry.operation,
                detail,
            }
        }
        OwedBy::Act(act) => Occurrence::Purged {
            what,
            reason: "purged",
            by: "principal act",
            behind,
            act: Some(act),
            number: None,
            chosen,
            counter: None,
        },
        OwedBy::Purge(number) => Occurrence::Purged {
            what,
            reason: "retention",
            by: "retention policy",
            behind,
            act: None,
            number: Some(number),
            chosen,
            counter: Some(Counter::RetentionPurged),
        },
    }
}

/// What still owes the audit log an entry, each once, oldest first.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct StillOwed {
    /// The addresses of the principal acts.
    pub(crate) acts: Vec<String>,
    /// The numbers, among the store's purges, of those under a retention
    /// policy.
    pub(crate) purges: Vec<u64>,
}

impl StillOwed {
    /// What `parinn doctor` says of the principal acts and of the purges
    /// under a retention policy whose audit entries are still owed: every
    /// act by address and every purge by number; nothing when there are
    /// none.
    pub(crate) fn findings(&self) -> Vec<String> {
        let acts = match self.acts.len() {
            0 => None,
            1 => Some("1 principal act is still owed its audit entry".to_owned()),
            n => Some(format!(
                "{n} principal acts are still owed their audit entry"
            )),
        };
        let purges = match self.purges.len() {
            0 => None,
            1 => {
                Some("1 purge under a retention policy is still owed its audit entries".to_owned())
            }
            n => Some(format!(
                "{n} purges under a retention policy are still owed their audit entries"
            )),
        };
        let numbers: Vec<String> = self.purges.iter().map(|n| format!("purge {n}")).collect();

        [(acts, &self.acts), (purges, &numbers)]
            .into_iter()
            .filter_map(|(owed, named)| Some((owed?, named.join(", "))))
            .map(|(owed, named)| {
                format!(
                    "{owed}, which the next command that takes an act, `parinn ingest` or \
                     `parinn rebuild` writes: {named}"
                )
            })
            .collect()
    }
}

/// What `store` still owes an audit entry.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub(crate) fn still_owed(store: &Store) -> Result<StillOwed, StoreError> {
    let mut owing = StillOwed::default();
    for owed in store.owed()? {
        match owed.by {
            OwedBy::Act(act) => push_new(&mut owing.acts, act.to_string()),
            OwedBy::Purge(number) => push_new(&mut owing.purges, number),
        }
    }

    Ok(owing)
}

/// Adds `item` to `items` unless they hold it.
fn push_new<T: PartialEq>(items: &mut Vec<T>, item: T) {
    if !items.contains(&item) {
        items.push(item);
    }
}

#[cfg(test)]
mod tests;
