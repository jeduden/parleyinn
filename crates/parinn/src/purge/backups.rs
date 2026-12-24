//! The backups a purge does not erase (SEC-31): each one the audit log
//! records, or that the log cannot be read, never an empty list in its
//! place (I6). A backup is recorded before it is written, so one cut
//! short is listed too; one that failed and was removed again is not.
//! One the principal removed or moved since is still listed where it was
//! written.

use std::collections::BTreeSet;
use std::io::Write;

use audit::AuditError;
use audit::entry::Entry;
use audit::log::Log;
use serde_json::{Value, json};

use crate::Context;

/// What the audit log says of the backups made.
pub(crate) enum Backups {
    /// Each destination recorded, once, in the order first recorded.
    Listed(Vec<String>),
    /// The log cannot be read: why.
    Unread(String),
}

/// The backups the audit log of `ctx`'s home records.
pub(crate) fn recorded(ctx: &Context) -> Backups {
    let entries = ctx.home().map_err(|e| e.to_string()).and_then(|home| {
        let log = Log::new(home.audit());
        log.entries().map_err(|e: AuditError| e.to_string())
    });
    crate::logged("list the backups a purge leaves", entries.as_ref());
    match entries {
        Ok(entries) => Backups::Listed(left(&entries)),
        Err(why) => Backups::Unread(why),
    }
}

/// Where `entries` record a backup that was not removed after it failed:
/// each destination once, in the order first recorded. A removal undoes
/// the latest backup started there alone, as an earlier one may have
/// been moved away.
pub(super) fn left(entries: &[Entry]) -> Vec<String> {
    let mut left: Vec<&str> = Vec::new();
    for entry in entries {
        left.extend(entry.started_backup());
        if let Some(removed) = entry.removed_backup()
            && let Some(latest) = left.iter().rposition(|dest| *dest == removed)
        {
            left.remove(latest);
        }
    }
    let mut seen = BTreeSet::new();
    left.retain(|dest| seen.insert(*dest));

    left.into_iter().map(str::to_owned).collect()
}

impl Backups {
    /// What to tell a person; nothing when none was made.
    pub(crate) fn said(&self) -> Option<String> {
        match self {
            Self::Listed(listed) if listed.is_empty() => None,
            Self::Listed(listed) => {
                let mut out =
                    "backups this purge did not erase, which may still hold the purged content:"
                        .to_owned();
                for dest in listed {
                    out.push_str("\n  ");
                    out.push_str(dest);
                }
                Some(out)
            }
            Self::Unread(why) => Some(format!(
                "the audit log could not be read, so the backups that may still hold the purged content cannot be listed: {why}"
            )),
        }
    }

    /// Puts them in the JSON `out`: `backups`, null with why in
    /// `backups_unread` when the log cannot be read.
    pub(crate) fn add_to(&self, out: &mut Value) {
        match self {
            Self::Listed(listed) => out["backups"] = json!(listed),
            Self::Unread(why) => {
                out["backups"] = Value::Null;
                out["backups_unread"] = json!(why);
            }
        }
    }
}

/// Says on `stderr` which backups a purge that reports on no other
/// output leaves.
pub(crate) fn warn(ctx: &Context, stderr: &mut dyn Write) {
    if let Some(said) = recorded(ctx).said() {
        let _ = writeln!(stderr, "parinn: {said}");
    }
}
