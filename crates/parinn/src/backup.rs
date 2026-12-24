//! `parinn backup create DIR [--json]` (ADM-06): writes the store, its
//! search index and payloads included, and the audit log with its chain
//! into a new directory, with none of the home's keys (SEC-10, PRV-08),
//! then checks the copy as `parinn verify` checks the home. It records
//! no principal act (§9.5), only an audit entry naming the copy and a
//! backup event.
//!
//! The entry is written before the copy is, so that a purge lists every
//! backup (SEC-31): none is written when the log cannot take the entry
//! with the whole path as it is, which it cannot when redaction would
//! change it (SEC-08). A backup that could not be written is removed, and
//! the log then says so.
//!
//! The backup event is a structural event in this node's device seat, in
//! its personal room (PRV-01). It is recorded once the copy is written
//! and before the copy is checked: so the copy does not hold its own
//! backup event, and a copy that is kept has one whatever its check finds.
//! It says how many writers and events the copy holds, and leaves its path
//! to the audit log. A backup whose event cannot be recorded stays, and
//! the command says so and exits 1.
//!
//! A copy that was written but fails its check is kept on purpose: the
//! command names it and exits 3, and a purge lists it as any other. Every
//! failure is audited and counted (I6), except where there is no home, as
//! none is made to count it in, or where the home is refused, as nothing
//! is written in it.
//!
//! The command line of `parinn backup restore` is read here too;
//! [`backup_restore`](mod@crate::backup_restore) does what it asks for.

use std::error::Error;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use administration::AdminError;
use administration::backup;
use administration::home::Home;
use administration::node::verifying_key;
use administration::verify::{Report, Shape, VerifyError, verify};
use audit::AuditError;
use audit::entry::{Counter, Kind, Occurrence, holds_path};
use audit::log::Log;
use key::random::OsEntropy;
use key::signing::PublicKey;
use record::id::Address;
use serde_json::json;
use store::{Store, StoreError};

use crate::backup_restore::backup_restore;
use crate::event::{inline, safe_json};
use crate::verify_command::{checked_shape, count_refused_algorithm};
use crate::{
    Context, EXIT_FAILURE, EXIT_INTEGRITY, EXIT_USAGE, LogSettings, appending_store, failed,
    log_redactor, open_node, store_failed, written,
};

const OP: &str = "backup create";

/// Why a backup was not written, or does not pass verify.
#[derive(Debug)]
enum Failure {
    /// The redaction patterns the destination's path needs are unknown.
    Patterns(String),
    /// The audit log cannot hold the destination's path as it is.
    Unnameable,
    /// The audit log took no entry for the backup.
    Unrecorded(Box<dyn Error>),
    Store(StoreError),
    Audit(AuditError),
    Verify(VerifyError),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Patterns(why) => write!(f, "{why}, so no backup is written"),
            Self::Unnameable => f.write_str(
                "the audit log cannot hold this directory's path as it is, so a purge could not name the backup: name another directory",
            ),
            Self::Unrecorded(e) => write!(
                f,
                "the audit log took no entry for the backup, so none is written: {e}"
            ),
            Self::Store(e) => e.fmt(f),
            Self::Audit(e) => e.fmt(f),
            Self::Verify(e) => e.fmt(f),
        }
    }
}

impl Error for Failure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Patterns(_) | Self::Unnameable => None,
            Self::Unrecorded(e) => Some(e.as_ref()),
            Self::Store(e) => Some(e),
            Self::Audit(e) => Some(e),
            Self::Verify(e) => Some(e),
        }
    }
}

impl From<StoreError> for Failure {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<AuditError> for Failure {
    fn from(e: AuditError) -> Self {
        Self::Audit(e)
    }
}

impl From<VerifyError> for Failure {
    fn from(e: VerifyError) -> Self {
        Self::Verify(e)
    }
}

/// What `parinn backup` does with a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verb {
    BackupCreate,
    BackupRestore,
}

/// What a command line asked for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    /// The directory the backup is written into, or that holds the copy.
    pub(crate) dir: PathBuf,
    /// Whether the backup restore is confirmed; a backup needs none.
    pub(crate) yes: bool,
    pub(crate) as_json: bool,
}

/// Reads the command line after `backup`.
fn parse(mut args: impl Iterator<Item = String>) -> Result<(Verb, Asked), String> {
    const WANTED: &str = "want create DIR or restore DIR";
    let (verb, wanted) = match args.next().as_deref() {
        Some("create") => (Verb::BackupCreate, "want create DIR"),
        Some("restore") => (Verb::BackupRestore, "want restore DIR"),
        Some(other) => return Err(format!("unknown subcommand {other:?}; {WANTED}")),
        None => return Err(WANTED.to_owned()),
    };
    let (mut dir, mut yes, mut as_json) = (None, false, false);
    for arg in args {
        match arg.as_str() {
            "--json" => as_json = true,
            "--yes" if verb == Verb::BackupRestore => yes = true,
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag:?}")),
            _ if dir.is_some() => return Err(format!("unexpected {arg:?}")),
            _ => dir = Some(PathBuf::from(arg)),
        }
    }
    let dir = dir.ok_or(wanted)?;

    Ok((verb, Asked { dir, yes, as_json }))
}

/// `parinn backup`.
pub(crate) fn backup(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    match parse(args) {
        Ok((Verb::BackupCreate, asked)) => create(ctx, &asked, stdout, stderr),
        Ok((Verb::BackupRestore, asked)) => backup_restore(ctx, &asked, stdout, stderr),
        Err(e) => {
            let _ = writeln!(stderr, "parinn backup: {e}");
            EXIT_USAGE
        }
    }
}

/// Writes the backup `asked` for, checks it and says where it is.
fn create(ctx: &Context, asked: &Asked, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let (home, mut store, key) = match opened(ctx, stderr) {
        Ok(opened) => opened,
        Err(code) => return code,
    };
    let dest = match backup::destination(&home, &asked.dir) {
        Ok(dest) => dest,
        Err(e) => {
            count(
                ctx,
                Kind::Rejected,
                "the backup's directory was refused",
                stderr,
            );
            return failed(OP, &inline(&e.to_string()), stderr);
        }
    };
    let named = match noted(ctx, &home, &dest) {
        Ok(named) => named,
        Err(why) => return undone(ctx, &dest, None, &why, stderr),
    };
    if let Err(why) = copy(&home, &store, &dest) {
        return undone(ctx, &dest, Some(named), &why, stderr);
    }
    let event = recorded(ctx, &home, &mut store, &dest, stderr);
    match checked(ctx, &dest, &key) {
        Ok((report, shape)) => {
            let line = said(asked, &dest, event, &report, shape);
            let told = written(writeln!(stdout, "{line}"), stderr);
            if event.is_none() { EXIT_FAILURE } else { told }
        }
        Err(why) => {
            count(ctx, Kind::Failed, "the backup does not pass verify", stderr);
            if let Failure::Verify(broken) = &why {
                count_refused_algorithm(ctx, OP, broken, stderr);
            }
            let said = format!(
                "the copy at {} was written, but does not pass verify: {why}",
                dest.display()
            );
            failed(OP, &inline(&said), stderr);
            EXIT_INTEGRITY
        }
    }
}

/// The home, its store and the device key a copy is checked against, or
/// the exit code of the failure it reported.
fn opened(ctx: &Context, stderr: &mut dyn Write) -> Result<(Home, Store, PublicKey), u8> {
    let home = ctx.home().map_err(|e| failed(OP, &e, stderr))?;
    if !home.store().exists() {
        let missing = format!("no store at {}", home.store().display());
        return Err(nothing(ctx, &home, &missing, stderr));
    }
    let store = appending_store(ctx, &home).map_err(|e| {
        count(ctx, Kind::Failed, "the store could not be opened", stderr);
        store_failed(ctx, OP, &e, stderr)
    })?;
    match verifying_key(&home, &store) {
        Ok(Some((key, _))) => Ok((home, store, key)),
        Ok(None) => Err(nothing(ctx, &home, "the store holds no record yet", stderr)),
        Err(e) => {
            count(
                ctx,
                Kind::Failed,
                "the device key could not be read",
                stderr,
            );
            Err(failed(OP, &e, stderr))
        }
    }
}

/// Reports, as `why` says it, that `home` has no record to back up,
/// counted where there is a home: none is made to count it in.
fn nothing(ctx: &Context, home: &Home, why: &str, stderr: &mut dyn Write) -> u8 {
    if home.root().exists() {
        count(ctx, Kind::Rejected, "there is no record to back up", stderr);
    }

    failed(OP, &why, stderr)
}

/// Writes the store into `dest`, then the audit log as far as it reached
/// while other processes still waited to write, so that both are of one
/// moment.
fn copy(home: &Home, store: &Store, dest: &Path) -> Result<(), Failure> {
    let log = Log::new(home.audit());
    let extent = store.copy_to(dest, || Ok::<_, Failure>(log.extent()?))?;

    Ok(log.copy_to(&dest.join("audit"), &extent)?)
}

/// `path` as the audit log can hold it, whole and as it is, so that a
/// purge can name the copy there (SEC-31): none for a path that is not
/// text, that no entry holds or that redaction would change (SEC-08).
///
/// # Errors
///
/// Fails, saying why, while the redaction patterns are unknown.
pub(crate) fn holdable_path<'a>(
    ctx: &Context,
    home: &Home,
    path: &'a Path,
) -> Result<Option<&'a str>, String> {
    let settings = LogSettings {
        managed: ctx.managed_policy.clone(),
        os_user: ctx.os_user,
    };
    let redactor = log_redactor(home, &settings)?;
    let held = |path: &&str| holds_path(path) && redactor.redact_text(path).text == **path;

    Ok(path.to_str().filter(held))
}

/// Records in the audit log that `dest` is to hold a backup, by its
/// whole path as it is, and returns that path; one the log cannot hold
/// so is refused.
fn noted<'a>(ctx: &Context, home: &Home, dest: &'a Path) -> Result<&'a str, Failure> {
    let destination = holdable_path(ctx, home, dest)
        .map_err(Failure::Patterns)?
        .ok_or(Failure::Unnameable)?;
    ctx.audit(&Occurrence::BackupStarted { destination })
        .map_err(Failure::Unrecorded)?;

    Ok(destination)
}

/// Records the backup event of the copy at `dest`, in the device seat a
/// node start gives, a new one where its node identity changed
/// (REC-24); its address. None when it cannot, which is audited, counted
/// and said: the backup stands.
fn recorded(
    ctx: &Context,
    home: &Home,
    store: &mut Store,
    dest: &Path,
    stderr: &mut dyn Write,
) -> Option<Address> {
    let node = open_node(ctx, home, store, stderr);
    let event = node.and_then(|node| {
        Store::open_read_only(&dest.join("store.db"))
            .map_err(AdminError::from)
            .and_then(|copy| backup::record(store, &node, &copy, &mut OsEntropy))
            .map_err(|e| e.to_string())
    });

    event
        .map_err(|why| {
            let detail = "the backup event could not be recorded";
            count(ctx, Kind::Failed, detail, stderr);
            let said = format!(
                "the copy at {} was written, but its backup event could not be recorded: {why}",
                dest.display()
            );
            failed(OP, &inline(&said), stderr)
        })
        .ok()
}

/// Checks the copy at `dest` as `parinn verify` checks the home: its
/// record, its shape within the same deadline (ENG-03), and its audit
/// log's chain.
fn checked(ctx: &Context, dest: &Path, key: &PublicKey) -> Result<(Report, Shape), Failure> {
    let copy = Store::open_read_only(&dest.join("store.db"))?;
    let report = verify(&copy, key)?;
    let shape = checked_shape(ctx, OP, &copy)?;
    Log::new(dest.join("audit")).verify()?;

    Ok((report, shape))
}

/// Counts a backup that could not be written and removes what is at
/// `dest`. Where the audit log `named` the backup before, it then
/// records that it is gone, so that a purge does not list it.
fn undone(
    ctx: &Context,
    dest: &Path,
    named: Option<&str>,
    why: &Failure,
    stderr: &mut dyn Write,
) -> u8 {
    count(ctx, Kind::Failed, "the backup could not be written", stderr);
    if remove(dest, stderr)
        && let Some(destination) = named
    {
        audit(ctx, &Occurrence::BackupRemoved { destination }, stderr);
    }

    failed(OP, &inline(&why.to_string()), stderr)
}

/// Removes the directory a failed backup made; whether it is gone,
/// saying so when it is not.
fn remove(dest: &Path, stderr: &mut dyn Write) -> bool {
    let removed = fs::remove_dir_all(dest);
    if let Err(e) = &removed {
        let said = format!("remove {}: {e}", dest.display());
        failed(OP, &inline(&said), stderr);
    }

    removed.is_ok()
}

/// Audits and counts a backup that failed.
fn count(ctx: &Context, kind: Kind, detail: &'static str, stderr: &mut dyn Write) {
    let occurrence = Occurrence::Degraded {
        kind,
        counter: Counter::BackupFailed,
        operation: OP,
        detail,
    };
    audit(ctx, &occurrence, stderr);
}

/// Audits `occurrence` of a backup that failed, saying so when the log
/// does not take it.
fn audit(ctx: &Context, occurrence: &Occurrence, stderr: &mut dyn Write) {
    if let Err(e) = ctx.audit(occurrence) {
        let _ = writeln!(stderr, "parinn {OP}: audit the failure: {e}");
    }
}

/// What the backup holds and how much of it was checked, for a person or
/// as JSON, which gives the address of its backup `event` too, null where
/// none could be recorded. Neither shows a path with what a terminal would
/// act on (SEC-06).
fn said(
    asked: &Asked,
    dest: &Path,
    event: Option<Address>,
    report: &Report,
    shape: Shape,
) -> String {
    let path = dest.display().to_string();
    let (events, writers) = (report.events, report.writers);
    let index_checked = shape == Shape::Checked;
    if asked.as_json {
        return safe_json(
            &json!({"backup": path, "events": events, "writers": writers,
            "index_checked": index_checked,
            "backup_event": event.map(|at| at.to_string())}),
        );
    }
    let but = if index_checked {
        ""
    } else {
        " but for its search index, which was not derived again in time"
    };

    format!(
        "backed up {events} events of {writers} writers to {}, checked{but}",
        inline(&path)
    )
}

#[cfg(test)]
mod tests;
