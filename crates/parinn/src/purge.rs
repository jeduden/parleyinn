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
//!
//! A purge erases nothing from a backup, so it lists every one the audit
//! log records, as do the commands that purge under a retention policy
//! or finish a pending purge (SEC-31).

pub(crate) mod backups;
pub(crate) mod erased;
pub(crate) mod pending;

use std::io::Write;

use administration::act::Act;
use administration::node::Node;
use administration::purge::{
    self, Behind, Done, Plan, Planned, Reason, Refusal, Scope, Selected, Selection,
};
use audit::entry::{Counter, Kind, Occurrence};
use key::random::OsEntropy;
use record::id::{RoomId, SeatId, Seq, WriterId};
use record::range::{Range, Writer};
use serde_json::json;
use store::{Residue, Store};

use crate::act::{Taking, at_terminal, unnoted};
use crate::event::safe_json;
use crate::{Context, EXIT_FAILURE, EXIT_USAGE, audit_outbox, failed, written};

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
    }
}

/// A failure of the work, whatever failed, by its message.
fn plain(e: impl std::fmt::Display) -> Failure {
    Failure::Plain(e.to_string())
}

/// The failure of a purge that erased nothing, audited and counted (I6)
/// with a typed reason, never the text of an error, which may name a
/// path (SEC-31).
fn uncarried(ctx: &Context, e: &administration::AdminError) -> Failure {
    let occurrence = Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::PurgeFailed,
        operation: OP,
        detail: uncarried_because(e),
    };
    crate::logged("audit a failed purge", ctx.audit(&occurrence));

    plain(e)
}

/// What the audit log says of why a purge erased nothing.
fn uncarried_because(e: &administration::AdminError) -> &'static str {
    match e {
        administration::AdminError::Store(e) if e.moved() => {
            "a purge erased nothing: other commands kept recording events while it looked for copies"
        }
        _ => "a purge erased nothing: the store or the random source failed",
    }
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
    finish(ctx, store, stderr);
    let (selection, scope) = chosen(store, node, &asked.wanted)?;
    let act = Act::Purge {
        ranges: selection.plans.iter().map(range_of).collect(),
        scope: scope.clone(),
        reason: asked.reason.clone(),
    };
    let event = administration::act::event(&act, &mut OsEntropy).map_err(plain)?;
    let owes = |plans: &[Plan], beside| erased::owed(&act, scope.as_deref(), plans, beside);
    let (plans, prompts) = (&selection.plans, &selection.prompt_commitments);
    let behind = Some(Behind::Act(event, &owes));
    // It fails only before its one transaction commits, so nothing is
    // erased or owed then; a failure after comes back in `done` (ADM-07).
    let done = purge::carry_out(store, node, plans, behind, prompts, &mut OsEntropy)
        .map_err(|e| uncarried(ctx, &e))?;
    let act_at = done.act.map(|a| a.to_string()).unwrap_or_default();
    let noted = audit_outbox::settle(ctx, store);
    erased::audit_left(ctx, &done);
    noted.map_err(|e| {
        backups::warn(ctx, stderr);
        Failure::Plain(unnoted(&act_at, e))
    })?;
    audit_refusals(ctx, &selection.kept);
    audit_undated(ctx, OP, selection.undated);
    audit_unconfirmed(ctx, store);
    if !done.finished.vacuumed {
        if let Some(kept) = erased::possible_said(&done) {
            let _ = writeln!(stderr, "{kept}");
        }
        let cause = done.finish_failure.map(|e| e.to_string());
        residue_left(ctx, store, cause.as_deref(), stderr);
        return Err(Failure::Code(EXIT_FAILURE));
    }
    let ranges: Vec<String> = done.plans.iter().map(range_of).collect();
    let tombstones: Vec<String> = done.tombstones.iter().map(ToString::to_string).collect();

    let backups = match backups::may_hold(&done) {
        false => backups::Backups::Listed(Vec::new()),
        true => backups::recorded(ctx),
    };

    Ok(if asked.as_json {
        let mut out = json!({"purged": done.erased, "ranges": ranges, "act": act_at,
               "tombstones": tombstones, "kept": selection.kept.len(),
               "copies": done.copies, "possible_copy_ranges": erased::possible_ranges(&done),
               "prompt_commitments": done.prompt_commitments,
               "unreferenced_payloads": done.unreferenced, "unread": done.unread,
               "undated": selection.undated});
        backups.add_to(&mut out);
        safe_json(&out)
    } else {
        let mut out = said(&done, &ranges, &tombstones, &selection);
        if let Some(listed) = backups.said() {
            out.push('\n');
            out.push_str(&listed);
        }
        out
    })
}

/// What the purge did, for a person: what it purged, and what the scope
/// held that it left.
fn said(done: &Done, ranges: &[String], tombstones: &[String], selection: &Selection) -> String {
    let mut out = erased::said(done, &listed(ranges), &listed(tombstones));
    if !selection.kept.is_empty() {
        out.push_str(&format!(
            "\nkept {} events of kinds a purge keeps:\n{}",
            selection.kept.len(),
            describe(&selection.kept, SHOWN)
        ));
    }
    if selection.undated > 0 {
        out.push_str(&format!(
            "\nkept {} events or prompt commitments with no recorded time, which a time window cannot date",
            selection.undated
        ));
    }

    out
}

/// The first [`SHOWN`] of `items` in a line, and how many more there are.
pub(crate) fn listed(items: &[String]) -> String {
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
pub(crate) fn range_of(plan: &Plan) -> String {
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

/// Audits and counts each of the `undated` events and prompt commitments
/// that `operation` left as its time window or retention policy could not
/// date them (ADM-07, SEC-31, I6).
pub(crate) fn audit_undated(ctx: &Context, operation: &'static str, undated: u64) {
    let Some(count) = erased::cases(undated) else {
        return;
    };
    let occurrence = Occurrence::Counted {
        kind: Kind::Rejected,
        counter: Counter::PurgeRefused,
        operation,
        count,
        detail: "events or prompt commitments kept: with no recorded time, no time window or retention policy dates them",
    };
    crate::logged("audit what a purge could not date", ctx.audit(&occurrence));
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

/// Writes the audit entries acts and retention purges still owe (OPS-07), then
/// finishes a purge a crash or a busy log cut short, when `store`
/// holds one (ADM-07, SEC-14), and lists on `stderr` the backups it
/// leaves (SEC-31): the next purge, ingest or rebuild does it; verify
/// only reports it. The transcript sources a purge could not confirm,
/// and whose command failed or was killed before it audited them, are
/// audited and counted here, whether or not the steps finish (SEC-31).
/// Each residue found is audited and counted before any step clears it, as
/// a purge a kill stopped never did so itself (SEC-31, I6). A step that
/// still cannot finish is audited and counted too, and never stops the
/// command that found it (I9); a purge that finished is noted.
pub(crate) fn finish(ctx: &Context, store: &mut Store, stderr: &mut dyn Write) {
    crate::logged(
        "audit the acts and purges owed an entry",
        audit_outbox::settle(ctx, store),
    );
    if !matches!(store.residue(), Ok(left) if left.is_empty()) {
        audit_residue(ctx, store, Pending::CutShort);
    }
    let done = store.finish_purge();
    if !matches!(&done, Ok(done) if done.nothing) {
        backups::warn(ctx, stderr);
    }
    crate::logged("finish a purge", done.as_ref());
    audit_unconfirmed(ctx, store);
    if left_over(&done) {
        let still = unnamed_residue(Pending::still(done.is_err()));
        crate::logged("audit a step that still fails", ctx.audit(&still));
    } else if matches!(&done, Ok(done) if done.vacuumed) {
        let finished = Occurrence::PurgeFinished { operation: OP };
        crate::logged("audit a finished purge", ctx.audit(&finished));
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

/// Why a purge whose transaction committed is pending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pending {
    /// A step that clears its residue failed.
    StepFailed,
    /// Another connection held a log of the store open.
    LogHeld,
    /// It stopped before it cleared its residue, or could not then.
    CutShort,
    /// The same, and a step failed again when this command took it up.
    CutShortThenFailed,
    /// The same, and a log was held open when this command took it up.
    CutShortThenHeld,
}

impl Pending {
    /// Why it is pending, a step having `failed` or none.
    pub(crate) fn of(failed: bool) -> Self {
        if failed {
            Self::StepFailed
        } else {
            Self::LogHeld
        }
    }

    /// Why one an earlier command left is still pending, a step having
    /// `failed` or none.
    fn still(failed: bool) -> Self {
        if failed {
            Self::CutShortThenFailed
        } else {
            Self::CutShortThenHeld
        }
    }

    /// What the audit log says of it: a typed reason, never the text of
    /// an error, which may name a path (SEC-31).
    fn detail(self) -> &'static str {
        match self {
            Self::StepFailed => {
                "a purge is pending: its transaction committed, but removing a payload file, clearing the search index or vacuuming the store failed"
            }
            Self::LogHeld => {
                "a purge is pending: its transaction committed, but another connection held a log of the store open, so it could not be vacuumed"
            }
            Self::CutShort => {
                "a purge is pending: its transaction committed, but an earlier command left residue it did not clear"
            }
            Self::CutShortThenFailed => {
                "a purge is pending: an earlier command left residue it did not clear, and removing a payload file, clearing the search index or vacuuming the store failed again"
            }
            Self::CutShortThenHeld => {
                "a purge is pending: an earlier command left residue it did not clear, and another connection held a log of the store open, so it could not be vacuumed"
            }
        }
    }
}

/// What the audit log says is left when the purge journal does not read.
const UNREAD: &str = "residue that cannot be named, as the purge journal does not read";

/// Audits and counts each residue a purge left in `store`, and why, and
/// returns them (SEC-31, I6). Where none can be named, one entry says that
/// the purge is pending, and that its journal does not read if that is why.
pub(crate) fn audit_residue(ctx: &Context, store: &Store, why: Pending) -> Vec<Residue> {
    let read = store.residue();
    crate::logged("read a purge's residue", read.as_ref());
    let unread = read.is_err();
    let residue = read.unwrap_or_default();
    let at: Vec<Option<String>> = residue.iter().map(Residue::at).collect();
    let mut entries: Vec<Occurrence<'_>> = residue
        .iter()
        .zip(&at)
        .map(|(left, at)| Occurrence::PurgeResidue {
            operation: OP,
            why: why.detail(),
            what: left.what(),
            at: at.as_deref(),
        })
        .collect();
    if unread {
        entries.push(unread_residue(why));
    } else if entries.is_empty() {
        entries.push(unnamed_residue(why));
    }
    crate::logged("audit a purge's residue", ctx.audit_all(&entries));

    residue
}

/// The entry of a pending purge that names no residue, and why it is
/// pending.
pub(crate) fn unnamed_residue(why: Pending) -> Occurrence<'static> {
    Occurrence::Degraded {
        kind: Kind::Failed,
        counter: Counter::PurgeUnfinished,
        operation: OP,
        detail: why.detail(),
    }
}

/// The entry of a pending purge whose residue cannot be named, as the
/// purge journal does not read, and why it is pending.
pub(crate) fn unread_residue(why: Pending) -> Occurrence<'static> {
    Occurrence::PurgeResidue {
        operation: OP,
        why: why.detail(),
        what: UNREAD,
        at: None,
    }
}

/// Audits and counts the residue a purge left for its next attempt, and
/// says so, with the `cause` of the step that failed if one did: the
/// purge is pending, and never that the range is erased (SEC-31).
fn residue_left(ctx: &Context, store: &Store, cause: Option<&str>, stderr: &mut dyn Write) {
    let left = audit_residue(ctx, store, Pending::of(cause.is_some()));
    let left: Vec<String> = left.iter().map(ToString::to_string).collect();
    let named = match left.is_empty() {
        true => String::new(),
        false => format!(" ({})", listed(&left)),
    };
    let _ = writeln!(
        stderr,
        "parinn purge: pending, not finished: residue remains{named}; {}",
        pending::FINISHES
    );
    backups::warn(ctx, stderr);
    if let Some(why) = cause {
        failed(OP, &why, stderr);
    }
}

#[cfg(test)]
pub(crate) mod tests;
