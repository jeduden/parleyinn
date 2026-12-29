//! The backups a purge does not erase (SEC-31): each one the audit log
//! records, or that the log cannot be read, never an empty list in its
//! place (I6). A backup is recorded before it is written, so one cut
//! short is listed too; one that failed and was removed again is not.
//! The copy a backup restore started from is listed as well, whichever
//! node made it. One the principal removed or moved since is still
//! listed at the path its entry names.

use std::collections::BTreeSet;
use std::io::Write;

use administration::purge::Done;
use audit::AuditError;
use audit::entry::Entry;
use audit::log::Log;
use serde_json::{Value, json};

use crate::Context;
use crate::event::inline;

/// What the audit log says of the backups it records.
pub(crate) enum Backups {
    /// The path of each, once, in the order first recorded.
    Listed(Vec<String>),
    /// The log cannot be read: why.
    Unread(String),
}

/// Whether a backup may hold what the purge `done` erased: any event's
/// content, or a payload no event references, which may be what an event
/// says that a backup holds, left by a command cut short before it ran
/// again. A prompt commitment is kept outside every backup (PRV-08).
pub(crate) fn may_hold(done: &Done) -> bool {
    done.erased > 0 || done.unreferenced > 0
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

/// Where `entries` record a backup that was not removed after it failed,
/// or a copy a backup restore started from: each path once, in the order
/// first recorded. A removal undoes the latest start of its own operation
/// there, `backup create`, and no other: an earlier backup may have been
/// moved away, and a backup is written only into a directory it made, so
/// the one removed was never the copy a backup restore read.
pub(super) fn left(entries: &[Entry]) -> Vec<String> {
    let mut left: Vec<(&str, &str)> = Vec::new();
    for entry in entries {
        let of_its_operation = |path| (entry.operation.as_str(), path);
        left.extend(entry.started_backup().map(of_its_operation));
        if let Some(removed) = entry.removed_backup().map(of_its_operation)
            && let Some(latest) = left.iter().rposition(|start| *start == removed)
        {
            left.remove(latest);
        }
    }
    let mut seen = BTreeSet::new();
    left.retain(|(_, path)| seen.insert(*path));

    left.into_iter().map(|(_, path)| path.to_owned()).collect()
}

impl Backups {
    /// What to tell a person; nothing when none is recorded. A path may be
    /// that of a copy another node made, so none reaches the terminal with
    /// a character it would act on (SEC-06).
    pub(crate) fn said(&self) -> Option<String> {
        match self {
            Self::Listed(listed) if listed.is_empty() => None,
            Self::Listed(listed) => {
                let mut out =
                    "backups this purge did not erase, which may still hold the purged content:"
                        .to_owned();
                for dest in listed {
                    out.push_str("\n  ");
                    out.push_str(&inline(dest));
                }
                Some(out)
            }
            Self::Unread(why) => Some(format!(
                "the audit log could not be read, so the backups that may still hold the purged content cannot be listed: {}",
                inline(why)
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
