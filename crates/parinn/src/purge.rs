//! `parinn purge SCOPE [--reason TEXT] [--json]` (ADM-07, SEC-14,
//! REC-17): erases the content a scope selects and records a tombstone
//! for each range it purges, a widening principal act at a terminal. The
//! scope is one of `--range`, `--run`, `--writer`, `--room`,
//! `--author`, `--before` and `--provenance`; a range or writer may be
//! written in any form ParleyInn shows or takes (RCL-08), a room as its
//! room id and an author as its seat id. ADM-07's other scopes come
//! later in M3.
//!
//! The command refuses, audits and counts what it may not purge, and
//! names each cause, never content (I6): an event the key set or room
//! state derives from, a run with a pending ingest marker, or nothing
//! left to erase. A range holding an event a purge keeps is refused
//! whole; another scope leaves such events in place, and says, audits
//! and counts that it did.

use std::io::Write;

use administration::act::Act;
use administration::node::Node;
use administration::purge::{
    self, Done, Plan, Planned, Reason, Refusal, Scope, Selected, Selection,
};
use audit::entry::{Counter, Kind, Occurrence};
use key::random::OsEntropy;
use record::id::{RoomId, SeatId, Seq, WriterId};
use record::range::{Range, Writer};
use serde_json::json;
use store::Store;

use crate::act::{Taking, at_terminal};
use crate::{Context, EXIT_FAILURE, EXIT_USAGE, failed, written};

const OP: &str = "purge";

/// The scope as typed: a range or a writer may be a label that only the
/// store can resolve.
#[derive(Debug, PartialEq, Eq)]
enum Wanted {
    Range(String),
    Writer(String),
    Done(Scope),
}

/// What a command line asked for.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    wanted: Wanted,
    reason: Option<String>,
    as_json: bool,
}

/// The scopes `parinn purge` takes.
const SCOPES: &str = "--range, --run, --writer, --room, --author, --before or --provenance";

/// Reads the command line after `purge`.
fn parse(mut args: impl Iterator<Item = String>) -> Result<Asked, String> {
    let (mut wanted, mut reason, mut as_json) = (None, None, false);
    while let Some(arg) = args.next() {
        let mut value = |flag: &str| args.next().ok_or(format!("{flag} wants a value"));
        let done = |scope: Result<Scope, administration::quarantine::Invalid>| {
            scope.map(Wanted::Done).map_err(|e| e.to_string())
        };
        let chosen = match arg.as_str() {
            "--json" => {
                as_json = true;
                continue;
            }
            "--reason" => {
                reason = Some(value("--reason")?);
                continue;
            }
            "--range" => Wanted::Range(value("--range")?),
            "--writer" => Wanted::Writer(value("--writer")?),
            "--room" => Wanted::Done(Scope::Room(
                RoomId::parse(&value("--room")?).map_err(|_| "--room wants a room id")?,
            )),
            "--author" => Wanted::Done(Scope::Author(
                SeatId::parse(&value("--author")?).map_err(|_| "--author wants a seat id")?,
            )),
            "--run" => done(Scope::run(&value("--run")?))?,
            "--before" => done(Scope::before(&value("--before")?))?,
            "--provenance" => done(Scope::provenance(&value("--provenance")?))?,
            flag if flag.starts_with("--") => {
                return Err(format!("unknown flag {flag:?}; want {SCOPES}"));
            }
            other => return Err(format!("unexpected {other:?}")),
        };
        if wanted.replace(chosen).is_some() {
            return Err("want one scope".to_owned());
        }
    }
    let wanted = wanted.ok_or(format!("want one of {SCOPES}"))?;

    Ok(Asked {
        wanted,
        reason,
        as_json,
    })
}

/// The writer and seqs `text` names, in any form ParleyInn takes. A
/// writer label no one assigned yet is assigned (RCL-08).
///
/// # Errors
///
/// Fails, saying why, on text that is no range, a label that names no
/// writer, or a full address whose room is not the writer's.
pub(crate) fn resolve(
    store: &mut Store,
    node: &Node,
    text: &str,
) -> Result<(WriterId, Seq, Seq), String> {
    let range = Range::parse(text).map_err(|e| e.to_string())?;
    let writer = match range.writer {
        Writer::Id(writer) => writer,
        Writer::Label(label) => {
            let find = |store: &Store| -> Result<Option<WriterId>, String> {
                let labels = store
                    .writer_labels(node.device_writer())
                    .map_err(|e| e.to_string())?;

                Ok(labels
                    .into_iter()
                    .find(|(_, l)| *l == label)
                    .map(|(w, _)| w))
            };
            match find(store)? {
                Some(writer) => writer,
                None => {
                    administration::label::assign_missing(
                        store,
                        node.device_writer(),
                        &mut OsEntropy,
                    )
                    .map_err(|e| e.to_string())?;
                    find(store)?.ok_or("no writer has that label")?
                }
            }
        }
    };
    if let Some(room) = range.room {
        let seat = store.seat(writer).map_err(|e| e.to_string())?;
        if seat.is_none_or(|s| s.room != room) {
            return Err("the writer has no seat in the room the address names".to_owned());
        }
    }

    Ok((writer, range.from, range.to))
}

/// Why a purge did not finish as asked.
enum Failure {
    /// A check already reported it, with this exit code.
    Code(u8),
    /// Something failed; the message says what.
    Plain(String),
    /// The range may not be purged (ADM-07).
    Refused(Vec<Refusal>),
    /// The transaction failed, or its erasure stands but a step after it
    /// failed: whether residue is journalled, and why.
    Unfinished { pending: bool, cause: String },
    /// The erasure stands, but the logs were held open and the vacuum
    /// waits.
    Residue,
}

/// `parinn purge`.
pub(crate) fn purge(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let asked = match parse(args) {
        Ok(asked) => asked,
        Err(e) => {
            let _ = writeln!(stderr, "parinn purge: {e}");
            return EXIT_USAGE;
        }
    };
    if let Err(code) = at_terminal(ctx, OP, stderr) {
        return code;
    }
    match carry(ctx, &asked, stderr) {
        Ok(line) => written(writeln!(stdout, "{line}"), stderr),
        Err(Failure::Code(code)) => code,
        Err(Failure::Plain(why)) => failed(OP, &why, stderr),
        Err(Failure::Refused(refusals)) => refused(ctx, &refusals, stderr),
        Err(Failure::Unfinished { pending, cause }) => unfinished(ctx, pending, &cause, stderr),
        Err(Failure::Residue) => residue(ctx, stderr),
    }
}

/// A failure of the work, whatever failed, by its message.
fn plain(e: impl std::fmt::Display) -> Failure {
    Failure::Plain(e.to_string())
}

/// Takes the purge `asked` for and says what it did.
fn carry(ctx: &Context, asked: &Asked, stderr: &mut dyn Write) -> Result<String, Failure> {
    let mut taking = Taking::open(ctx).map_err(plain)?;
    let first_look = Act::Purge {
        ranges: Vec::new(),
        scope: None,
        reason: asked.reason.clone(),
    };
    taking
        .permit(ctx, OP, &first_look, stderr)
        .map_err(Failure::Code)?;
    let (store, node) = (&mut taking.store, &taking.node);
    // A purge a kill cut short is finished before this one's own work
    // (ADM-07).
    finish(ctx, store);
    let (mut selection, scope) = chosen(store, node, &asked.wanted)?;
    let copies = purge::copies(store, &selection.plans, &Reason::Purged).map_err(plain)?;
    let copied: u64 = copies.plans.iter().map(|p| p.held).sum();
    selection.plans.extend(copies.plans);
    let ranges: Vec<String> = selection.plans.iter().map(range_of).collect();
    let act = Act::Purge {
        ranges: ranges.clone(),
        scope: scope.clone(),
        reason: asked.reason.clone(),
    };
    let event = administration::act::event(&act, &mut OsEntropy).map_err(plain)?;
    let done = purge::carry_out(
        store,
        node,
        &selection.plans,
        Some(event),
        &selection.commitments,
        &mut OsEntropy,
    );
    let done = done.map_err(|e| stands(store, &e))?;
    let act_at = done.act.map(|a| a.to_string()).unwrap_or_default();
    for range in &ranges {
        let said = Occurrence::Purged {
            scope: range,
            reason: "purged",
            by: "principal act",
            behind: &act_at,
            selected: scope.as_deref(),
            counter: None,
        };
        ctx.audit(&said).map_err(unnoted)?;
    }
    audit_refusals(ctx, &selection.kept);
    audit_undated(ctx, selection.undated);
    audit_unread(ctx, copies.unread + done.unread);
    audit_unconfirmed(ctx, store);
    if !done.finished.vacuumed {
        return Err(Failure::Residue);
    }
    let tombstones: Vec<String> = done.tombstones.iter().map(ToString::to_string).collect();

    Ok(if asked.as_json {
        json!({"purged": done.erased, "ranges": ranges, "act": act_at,
               "tombstones": tombstones, "kept": selection.kept.len(),
               "copies": copied, "prompts": done.prompts,
               "undated": selection.undated})
        .to_string()
    } else {
        said(&done, copied, &ranges, &tombstones, &selection)
    })
}

/// What the purge did, for a person: what it purged, and what the scope
/// held that it left.
fn said(
    done: &Done,
    copied: u64,
    ranges: &[String],
    tombstones: &[String],
    selection: &Selection,
) -> String {
    let (ranges, tombstones) = (listed(ranges), listed(tombstones));
    let erased = done.erased;
    let mut out = format!("purged {erased} events of {ranges}; tombstones {tombstones}");
    if copied > 0 {
        out.push_str(&format!(
            "
{copied} of them recall results that held a copy of a purged event"
        ));
    }
    if done.prompts > 0 {
        out.push_str(&format!(
            "
erased {} prompt commitments",
            done.prompts
        ));
    }
    if !selection.kept.is_empty() {
        out.push_str(&format!(
            "\nkept {} events of kinds a purge keeps:\n{}",
            selection.kept.len(),
            describe(&selection.kept, SHOWN)
        ));
    }
    if selection.undated > 0 {
        out.push_str(&format!(
            "\nkept {} events with no transcript timestamp, which a time window cannot date",
            selection.undated
        ));
    }

    out
}

/// The first [`SHOWN`] of `items` in a line, and how many more there are.
fn listed(items: &[String]) -> String {
    let mut out = items
        .iter()
        .take(SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if items.len() > SHOWN {
        out.push_str(&format!(" and {} more", items.len() - SHOWN));
    }

    out
}

/// The range a plan erases, as the act and the audit log name it.
fn range_of(plan: &Plan) -> String {
    let erase = plan.erase;

    format!("{}:{}-{}", erase.writer, erase.first, erase.last)
}

/// The ranges `wanted` selects, and the scope's words when it is no
/// range.
fn chosen(
    store: &mut Store,
    node: &Node,
    wanted: &Wanted,
) -> Result<(Selection, Option<String>), Failure> {
    let scope = match wanted {
        Wanted::Range(text) => {
            let (writer, first, last) = resolve(store, node, text).map_err(plain)?;
            let planned = purge::plan(store, writer, first, last, &Reason::Purged);
            return match planned.map_err(plain)? {
                Planned::Ready(plan) => Ok((
                    Selection {
                        plans: vec![*plan],
                        ..Selection::default()
                    },
                    None,
                )),
                Planned::Refused(refusals) => Err(Failure::Refused(refusals)),
            };
        }
        Wanted::Writer(text) => {
            let (writer, _, _) = resolve(store, node, &format!("{text}:1")).map_err(plain)?;
            Scope::Writer(writer)
        }
        Wanted::Done(scope) => scope.clone(),
    };
    match purge::select(store, &scope).map_err(plain)? {
        Selected::Ready(selection) => Ok((selection, Some(scope.describe()))),
        Selected::Refused(refusals) => Err(Failure::Refused(refusals)),
    }
}

/// The failure to note a recorded purge in the audit log.
fn unnoted(e: impl std::fmt::Display) -> Failure {
    plain(format!(
        "the purge is recorded, but the audit log took no note of it: {e}"
    ))
}

/// A purge that failed after its transaction left residue journalled, or
/// failed before it.
fn stands(store: &Store, cause: &dyn std::fmt::Display) -> Failure {
    Failure::Unfinished {
        pending: store.purge_pending().unwrap_or(false),
        cause: cause.to_string(),
    }
}

/// Audits and counts each cause that refused the range, and names it.
fn refused(ctx: &Context, refusals: &[Refusal], stderr: &mut dyn Write) -> u8 {
    audit_refusals(ctx, refusals);
    let _ = writeln!(
        stderr,
        "parinn purge: refused:\n{}",
        describe(refusals, SHOWN)
    );

    EXIT_FAILURE
}

/// Audits and counts each cause that refused a range: one entry for each
/// kind of event kept, not one for each event (ADM-07, I6).
pub(crate) fn audit_refusals(ctx: &Context, refusals: &[Refusal]) {
    let mut kept: Vec<&str> = Vec::new();
    for refusal in refusals {
        let key = match refusal {
            Refusal::NothingHeld => "range".to_owned(),
            Refusal::NothingSelected => "scope".to_owned(),
            Refusal::Kept { kind, .. } => kind.as_str().to_owned(),
            Refusal::PendingIngest { writer } => writer.to_string(),
        };
        if let Refusal::Kept { kind, .. } = refusal {
            if kept.contains(&kind.as_str()) {
                continue;
            }
            kept.push(kind.as_str());
        }
        let occurrence = Occurrence::Keyed {
            kind: Kind::Rejected,
            counter: Counter::PurgeRefused,
            operation: OP,
            detail: refusal.detail(),
            key: &key,
        };
        crate::logged("audit a purge's refusal", ctx.audit(&occurrence));
    }
}

/// Audits and counts that a time window left events it could not date
/// (ADM-07, I6).
fn audit_undated(ctx: &Context, undated: u64) {
    if undated == 0 {
        return;
    }
    let occurrence = Occurrence::Keyed {
        kind: Kind::Rejected,
        counter: Counter::PurgeRefused,
        operation: OP,
        detail: "kept: events with no transcript timestamp, which a time window cannot date",
        key: "before",
    };
    crate::logged(
        "audit the undated events a purge kept",
        ctx.audit(&occurrence),
    );
}

/// Audits and counts that a purge could not read some events to look
/// for copies of what it purged, or for their prompt ids (SEC-31, I6).
pub(crate) fn audit_unread(ctx: &Context, unread: u64) {
    if unread == 0 {
        return;
    }
    let occurrence = Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::PurgeUnfinished,
        operation: OP,
        detail: "a purge could not read a damaged event to look for copies or prompt ids",
    };
    crate::logged("audit a purge's unread events", ctx.audit(&occurrence));
}

/// How many causes a refusal names on the terminal; every one is audited.
const SHOWN: usize = 20;

/// The causes of a refusal, one to a line, the first `limit` of them and
/// how many more there are.
fn describe(refusals: &[Refusal], limit: usize) -> String {
    let mut lines: Vec<String> = refusals
        .iter()
        .take(limit)
        .map(|r| format!("  {r}"))
        .collect();
    if refusals.len() > limit {
        lines.push(format!("  and {} more", refusals.len() - limit));
    }

    lines.join("\n")
}

/// Finishes a purge a crash or a busy log cut short, when `store`
/// holds one (ADM-07, SEC-14): the next purge, ingest or rebuild does
/// it; verify only reports it. The transcript sources a purge could not
/// confirm, and whose command failed or was killed before it audited
/// them, are audited and counted here, whether or not the steps finish
/// (SEC-31). A step that still cannot finish is audited and counted
/// (I6), and never stops the command that found it (I9).
pub(crate) fn finish(ctx: &Context, store: &mut Store) {
    let done = store.finish_purge();
    crate::logged("finish a purge", done.as_ref());
    audit_unconfirmed(ctx, store);
    if left_over(&done) {
        audit_residue(ctx);
    }
}

/// Whether finishing a purge left residue: a step failed, or the logs
/// could not be checkpointed because another connection held them.
fn left_over(done: &Result<store::Finished, store::StoreError>) -> bool {
    match done {
        Ok(done) => !(done.nothing || done.vacuumed),
        Err(_) => true,
    }
}

/// Audits and counts the transcript sources a purge could not read to
/// recompute their consumed-prefix hash (SEC-31, I6): each one `store`
/// still journals, which leaves the journal only once the audit log
/// holds its entry. An entry the audit log refuses stops the pass and
/// keeps the rest journalled for the next purge, ingest or rebuild, so a
/// failed or killed command loses none; one killed between its entry
/// and the journal audits that source again.
pub(crate) fn audit_unconfirmed(ctx: &Context, store: &mut Store) {
    let cleared = clear_as_noted(store, &mut || unconfirmed_noted(ctx));
    crate::logged("clear the audited unconfirmed prefix hashes", cleared);
}

/// Has `noted` audit one unconfirmed source for each `store` journals,
/// until it takes none, and takes off the journal as many as it took.
fn clear_as_noted(
    store: &mut Store,
    noted: &mut dyn FnMut() -> bool,
) -> Result<(), store::StoreError> {
    let owed = store.unconfirmed()?;
    let mut audited = 0;
    while audited < owed && noted() {
        audited += 1;
    }

    store.unconfirmed_audited(audited)
}

/// Audits and counts one unconfirmed consumed-prefix hash; whether the
/// audit log took the entry.
fn unconfirmed_noted(ctx: &Context) -> bool {
    let occurrence = Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::TranscriptPrefixUnconfirmed,
        operation: OP,
        detail: "a purge could not read a transcript; its source's prefix hash confirms nothing",
    };
    let noted = ctx.audit(&occurrence);
    let took = noted.is_ok();
    crate::logged("audit an unconfirmed prefix hash", noted);

    took
}

/// Audits and counts the residue a purge left.
pub(crate) fn audit_residue(ctx: &Context) {
    let occurrence = Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::PurgeUnfinished,
        operation: OP,
        detail: "a purge is pending: its transaction committed, but residue it could not yet clear remains",
    };
    crate::logged("audit a purge's residue", ctx.audit(&occurrence));
}

/// Reports a purge whose transaction failed, or whose erasure stands but
/// whose finishing steps could not complete.
fn unfinished(ctx: &Context, pending: bool, cause: &str, stderr: &mut dyn Write) -> u8 {
    if pending {
        let _ = residue(ctx, stderr);
    }

    failed(OP, &cause, stderr)
}

/// Audits and counts the residue a purge left for its next attempt, and
/// says so: the purge is pending, and never that the range is erased
/// (SEC-31).
fn residue(ctx: &Context, stderr: &mut dyn Write) -> u8 {
    audit_residue(ctx);
    let _ = writeln!(
        stderr,
        "parinn purge: pending, not finished: residue remains (payload files, search postings, or free pages the store could not yet vacuum); the next parinn purge, parinn ingest or parinn rebuild finishes it"
    );

    EXIT_FAILURE
}

#[cfg(test)]
pub(crate) mod tests;
