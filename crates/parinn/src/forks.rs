//! Two different events at one (writer, seq) (PEER-10, REC-21): the
//! node keeps the first head it saw, refuses the later one, and says
//! so. [`refuse`] is the one entry a history brought in from elsewhere
//! goes through: M3's backup restore (ADM-06), M9's room bundle import
//! (REC-23) and M8's peer sync call it, so the refusal is the same
//! wherever the second history comes from. It stores nothing of the
//! refused history but the writer, the seq range and the two digests
//! (I1), counts and audits each refusal, a repeated one too, as
//! `fork_conflict` (I6), and marks no writer `equivocated`: until seals
//! ship (REC-18, M7) nothing authenticates a copy. `parinn verify` reads
//! the refusals back and reports them as integrity `refused` (VIEW-10).
//!
//! What is refused whole takes nothing of the later history in, so its
//! caller finds the forks with [`find`] and audits them, recording none.

use std::collections::BTreeSet;

use administration::home::Home;
use audit::entry::{Counter, Kind, Occurrence};
use record::chain::Link;
use record::fork::Fork;
use serde_json::{Value, json};
use store::{Store, StoreError};

/// What one [`refuse`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The forks refused, recorded before or not: each is in the audit
    /// log, unless the log refused its entry.
    pub forks: Vec<Fork>,
    /// How many of those entries the audit log refused. The fork stays
    /// recorded and `parinn verify` reports it; the caller says on
    /// stderr that its entry is missing (I6).
    pub unaudited: usize,
}

/// The entry for `fork`, keyed by its writer and seq range.
fn occurrence<'a>(key: &'a str, operation: &'static str) -> Occurrence<'a> {
    Occurrence::Keyed {
        kind: Kind::Rejected,
        counter: Counter::ForkConflict,
        operation,
        detail: "refused a second event at one seq of writer",
        key,
    }
}

/// Refuses what `offered`, a history brought in by `operation`, holds
/// against the events `home`'s store holds at the same addresses: the
/// first head seen wins, nothing held is rewritten, and each fork is
/// recorded once and audited every time it is refused (REC-21), through
/// `audit`, which says whether the audit log took the entry.
///
/// # Errors
///
/// Fails when the store cannot be opened or read, or the refusal
/// cannot be recorded.
pub fn refuse(
    home: &Home,
    offered: &[Link],
    operation: &'static str,
    audit: &mut dyn FnMut(&Occurrence<'_>) -> bool,
) -> Result<Refused, StoreError> {
    let forks = Store::open(&home.store())?.refuse_forks(offered)?;
    let unaudited = audit_each(&forks, operation, audit);

    Ok(Refused { forks, unaudited })
}

/// Has `audit`, which says whether the audit log took the entry, take one
/// for each of `forks`, which `operation` refused; how many it did not.
pub(crate) fn audit_each(
    forks: &[Fork],
    operation: &'static str,
    audit: &mut dyn FnMut(&Occurrence<'_>) -> bool,
) -> usize {
    let refused = |f: &&Fork| {
        let key = format!("{}:{}-{}", f.writer, f.first, f.last);
        !audit(&occurrence(&key, operation))
    };

    forks.iter().filter(refused).count()
}

/// The forks [`refuse`] would refuse of `offered` against what `store`
/// holds. It records none, and keeps no link of a held event at an address
/// not offered, as a writer's log may be long.
///
/// # Errors
///
/// Fails when the store cannot be read.
pub(crate) fn find(store: &Store, offered: &[Link]) -> Result<Vec<Fork>, StoreError> {
    let addresses: BTreeSet<_> = offered.iter().map(|l| l.header.address).collect();
    let writers: BTreeSet<_> = addresses.iter().map(|a| a.writer).collect();
    let mut held = Vec::new();
    for writer in writers {
        store.visit_log(writer, &|_, _| true, &mut |s| {
            if addresses.contains(&s.link.header.address) {
                held.push(s.link);
            }
        })?;
    }

    Ok(record::fork::find(&held, offered))
}

/// The refusals as `parinn verify --json` shows them: writer, seq range
/// and the two digests.
pub(crate) fn json(forks: &[Fork]) -> Value {
    forks
        .iter()
        .map(|f| {
            json!({
                "writer": f.writer.to_string(),
                "first": f.first.get(),
                "last": f.last.get(),
                "held": f.held.to_string(),
                "offered": f.offered.to_string(),
            })
        })
        .collect()
}

/// One line per refusal, for `parinn verify` and `parinn status`.
pub(crate) fn lines(forks: &[Fork]) -> Vec<String> {
    forks.iter().map(|f| format!("refused: {f}")).collect()
}

#[cfg(test)]
pub(crate) mod tests;
