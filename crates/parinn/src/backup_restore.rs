//! `parinn backup restore DIR [--yes] [--json]` (ADM-06): shows what of
//! the copy at DIR this node would reinstate as received events, what it
//! refuses and which pins of the copy will not restore, and does it once
//! `--yes` confirms it: a widening principal act, taken at a terminal
//! (OWN-12) and while the residual risks open here permit one (OWN-22),
//! before the copy is checked and again before anything is recorded.
//! Without `--yes`, and where the copy brings nothing, it changes nothing
//! but what a node's start records.
//!
//! The copy has to pass `parinn verify`, its search index and its audit
//! log included, before anything of it is planned, and its path has to be
//! one the audit log can hold, as a purge lists the copy by it (SEC-31).
//! A confirmed backup restore says what it does, the pins that will not
//! restore included, then records its start in the audit log, then each
//! refused segment (REC-21), and only then reinstates the rest with its
//! principal act and arrival events, all of it or nothing (PRV-13). The
//! act owes the audit log its entry, written once it is recorded (OPS-07),
//! and the outcome is said last. With `--json` the plan and the outcome are
//! one object each, on a line of its own.
//!
//! What refuses the whole backup restore is named, each cause and each
//! refused segment audited and counted under its own key and none
//! recorded, and so is every failure (I6). It exits 3 when a segment is
//! refused, whether the rest is reinstated or fails, and when the copy, or
//! this home with the copy's events in it, does not pass verify.

mod failure;
mod refusals;
mod said;

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use administration::AdminError;
use administration::act::Act;
use administration::backup_restore::{Done, Plan, Planned, carry_out, plan, verify_copy};
use administration::home::Home;
use administration::refused_segment::record_one;
use administration::verify::{Shape, verify};
use audit::entry::Occurrence;
use audit::log::Log;
use key::random::OsEntropy;
use store::Store;

use crate::act::{Taking, at_terminal};
use crate::backup::{Asked, holdable_path};
use crate::verify_command::checked_shape;
use crate::{Context, EXIT_INTEGRITY, EXIT_OK, audit_outbox, failed, forks, written};

use failure::{Failure, report};
use said::Said;

const OP: &str = "backup restore";

/// The act the gate is asked for and the audit entry owed is of: the one
/// goes by an act's class alone, the other by its kind.
const ANY: Act = Act::BackupRestore { ranges: Vec::new() };

/// `parinn backup restore`.
pub(crate) fn backup_restore(
    ctx: &Context,
    asked: &Asked,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    if let Err(code) = at_terminal(ctx, OP, stderr) {
        return code;
    }
    let mut taking = match Taking::open(ctx) {
        Ok(taking) => taking,
        Err(e) => return failed(OP, &e, stderr),
    };
    if let Err(code) = taking.permit(ctx, OP, &ANY, stderr) {
        return code;
    }
    let done = checked(ctx, &taking.home, &asked.dir).and_then(|copy| {
        match plan(&taking.store, &taking.node, &copy.store)? {
            Planned::Ready(plan) => carry(ctx, asked, &mut taking, &copy, &plan, stdout, stderr),
            Planned::Refused {
                causes,
                refused_segments,
                offered,
            } => {
                let refused = (&causes[..], &refused_segments[..], &offered[..]);

                Ok(refusals::whole(ctx, &taking.store, refused, stderr)?)
            }
        }
    });

    done.unwrap_or_else(|why| report(ctx, &why, stderr))
}

/// A copy that passed `parinn verify`.
struct Checked {
    /// Its directory, as the audit log can hold it.
    path: String,
    store: Store,
    /// Whether its search index was derived again in time.
    index_checked: bool,
}

/// Opens the copy at `dir` and checks it as `parinn verify` checks a home:
/// its record, its shape within the same deadline (ENG-03) and its audit
/// log's chain, which holds an entry of the backup at least.
fn checked(ctx: &Context, home: &Home, dir: &Path) -> Result<Checked, Failure> {
    let unreadable = |source| Failure::Unreadable {
        dir: dir.to_path_buf(),
        source,
    };
    let real = fs::canonicalize(dir).map_err(unreadable)?;
    let path = holdable_path(ctx, home, &real)
        .map_err(Failure::Patterns)?
        .ok_or(Failure::Unnameable)?;
    let file = real.join("store.db");
    if !file.try_exists().map_err(unreadable)? {
        return Err(Failure::NoStore(file));
    }
    let store = Store::open_read_only(&file).map_err(Failure::Opened)?;
    verify_copy(&store)?;
    let shape = checked_shape(ctx, OP, &store)?;
    if Log::new(real.join("audit")).verify()?.entries == 0 {
        return Err(Failure::NoEntry);
    }

    Ok(Checked {
        path: path.to_owned(),
        store,
        index_checked: shape == Shape::Checked,
    })
}

/// Says what `plan` does with `copy` and, once confirmed, does it and says
/// what it recorded. As checking the copy may take long, what permits the
/// act is read again before anything is recorded (OWN-22). A segment the
/// plan refuses decides the exit code, whatever else fails then.
fn carry(
    ctx: &Context,
    asked: &Asked,
    taking: &mut Taking,
    copy: &Checked,
    plan: &Plan,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<u8, Failure> {
    let said = Said {
        copy: &copy.path,
        plan,
        index_checked: copy.index_checked,
    };
    let nothing = said.nothing();
    let confirmed = asked.yes && nothing.is_none();
    let planned = if asked.as_json {
        said.json()
    } else {
        nothing.unwrap_or_else(|| said.lines(confirmed))
    };
    say(&planned, stdout).map_err(Failure::Unsaid)?;
    if !confirmed {
        return Ok(EXIT_OK);
    }
    if let Err(code) = taking.permit_again(ctx, OP, &ANY, stderr) {
        return Ok(code);
    }
    let exits = |code| {
        if plan.refused_segments.is_empty() {
            code
        } else {
            EXIT_INTEGRITY
        }
    };
    let done = match make(ctx, taking, copy, plan, stderr) {
        Ok(done) => done,
        Err(why) => return Ok(exits(report(ctx, &why, stderr))),
    };
    // An act the log takes no note of stands, so the outcome is said all
    // the same.
    if let Some(done) = &done {
        taking.settle(ctx, OP, done.act, stderr);
    }
    let outcome = if asked.as_json {
        said.outcome(done.as_ref())
    } else {
        said.made(done.as_ref())
    };
    let told = written(say(&outcome, stdout), stderr);

    Ok(exits(
        taking.all_noted().map_or_else(|code| code, |()| told),
    ))
}

/// Writes `text` and a line break to `stdout`, through to its end.
fn say(text: &str, stdout: &mut dyn Write) -> io::Result<()> {
    writeln!(stdout, "{text}")?;

    stdout.flush()
}

/// Makes the backup restore of `copy` that `plan` shows: no act is taken
/// where it reinstates nothing. The audit log names the copy first, so
/// that a purge lists it whatever comes after (SEC-31). A home that would
/// not pass verify is checked again as it was left, without the copy.
fn make(
    ctx: &Context,
    taking: &mut Taking,
    copy: &Checked,
    plan: &Plan,
    stderr: &mut dyn Write,
) -> Result<Option<Done>, Failure> {
    ctx.audit(&Occurrence::BackupRestoreStarted { copy: &copy.path })
        .map_err(Failure::Unrecorded)?;
    record_refused(ctx, taking, plan, stderr)?;
    if plan.reinstates_nothing() {
        return Ok(None);
    }
    let (store, node) = (&mut taking.store, &taking.node);
    let owed = [audit_outbox::owing(OP, &ANY)];
    let done = carry_out(store, node, &copy.store, plan, &owed, &mut OsEntropy);

    done.map(Some).map_err(|e| {
        let own = || verify(store, &node.device().public()).err();
        Failure::not_carried_out(ctx, taking.home.root(), e, own, stderr)
    })
}

/// Records each refused segment of `plan` in this node's device seat, once
/// per writer and reason, and audits and counts every refusal (REC-21): a
/// second event at one seq as each history brought in from elsewhere does
/// (PEER-10).
fn record_refused(
    ctx: &Context,
    taking: &mut Taking,
    plan: &Plan,
    stderr: &mut dyn Write,
) -> Result<(), Failure> {
    let device = taking.node.device_writer();
    for segment in &plan.refused_segments {
        record_one(&mut taking.store, device, segment, &mut OsEntropy)?;
        refusals::claimed(ctx, segment, stderr);
    }
    if plan.offered.is_empty() {
        return Ok(());
    }
    let mut audit = |o: &Occurrence<'_>| ctx.audit(o).is_ok();
    let forks = forks::refuse(&taking.home, &plan.offered, OP, &mut audit);
    let unaudited = forks.map_err(AdminError::from)?.unaudited;
    refusals::second_events_unaudited(unaudited, stderr);

    Ok(())
}

#[cfg(test)]
mod tests;
