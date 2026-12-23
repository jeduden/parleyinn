//! `parinn backup create DIR [--json]` (ADM-06): writes the store, its
//! search index, the payloads and the audit log with its chain into a
//! new directory, with no key of the node's (SEC-10), then checks the
//! copy as `parinn verify` checks a record. It records no principal act
//! (§9.5), only an audit entry naming the copy, which a purge has to
//! list (SEC-31); a copy whose entry cannot be written is removed.
//! Every failure is audited and counted (I6).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use administration::backup;
use administration::home::Home;
use administration::node::verifying_key;
use administration::verify::Report;
use audit::entry::{Counter, Kind, Occurrence};
use audit::log::Log;
use key::signing::PublicKey;
use serde_json::json;
use store::Store;

use crate::{
    Context, EXIT_INTEGRITY, EXIT_USAGE, LogSettings, failed, log_redactor, store_failed, written,
};

const OP: &str = "backup create";

/// What a command line asked for.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    dir: PathBuf,
    as_json: bool,
}

/// Reads the command line after `backup`.
fn parse(mut args: impl Iterator<Item = String>) -> Result<Asked, String> {
    match args.next().as_deref() {
        Some("create") => {}
        Some(other) => return Err(format!("unknown subcommand {other:?}; want create DIR")),
        None => return Err("want create DIR".to_owned()),
    }
    let (mut dir, mut as_json) = (None, false);
    for arg in args {
        match arg.as_str() {
            "--json" => as_json = true,
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag:?}")),
            _ if dir.is_some() => return Err(format!("unexpected {arg:?}")),
            _ => dir = Some(PathBuf::from(arg)),
        }
    }
    let dir = dir.ok_or("want create DIR")?;

    Ok(Asked { dir, as_json })
}

/// `parinn backup`.
pub(crate) fn backup(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    match parse(args) {
        Ok(asked) => create(ctx, &asked, stdout, stderr),
        Err(e) => {
            let _ = writeln!(stderr, "parinn backup: {e}");
            EXIT_USAGE
        }
    }
}

/// Writes the backup `asked` for, checks it and says where it is.
fn create(ctx: &Context, asked: &Asked, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let (home, store, key) = match source(ctx, stderr) {
        Ok(source) => source,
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
            return failed(OP, &e, stderr);
        }
    };
    if let Err(why) = copy(&home, &store, &dest).and_then(|()| noted(ctx, &home, &dest)) {
        count(ctx, Kind::Failed, "the backup could not be written", stderr);
        remove(&dest, stderr);
        return failed(OP, &why, stderr);
    }
    match checked(&dest, &key) {
        Ok(report) => written(writeln!(stdout, "{}", said(asked, &dest, &report)), stderr),
        Err(why) => {
            count(ctx, Kind::Failed, "the backup does not pass verify", stderr);
            let _ = writeln!(
                stderr,
                "parinn {OP}: the copy at {} was written, but does not pass verify: {why}",
                dest.display()
            );
            EXIT_INTEGRITY
        }
    }
}

/// The home, its store and the device key a copy is checked against, or
/// the exit code of the failure it reported.
fn source(ctx: &Context, stderr: &mut dyn Write) -> Result<(Home, Store, PublicKey), u8> {
    let home = ctx.home().map_err(|e| failed(OP, &e, stderr))?;
    if !home.store().exists() {
        let missing = format!("no store at {}", home.store().display());
        return Err(failed(OP, &missing, stderr));
    }
    let store = Store::open(&home.store()).map_err(|e| store_failed(ctx, OP, &e, stderr))?;
    match verifying_key(&home, &store) {
        Ok(Some((key, _))) => Ok((home, store, key)),
        Ok(None) => Err(failed(OP, &"the store holds no record yet", stderr)),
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

/// Writes the store and then the audit log into `dest`.
fn copy(home: &Home, store: &Store, dest: &Path) -> Result<(), String> {
    store.copy_to(dest).map_err(|e| e.to_string())?;

    Log::new(home.audit())
        .copy_to(&dest.join("audit"))
        .map_err(|e| e.to_string())
}

/// Records in the audit log that `dest` holds a backup, its path
/// redacted as a log line is (SEC-08).
fn noted(ctx: &Context, home: &Home, dest: &Path) -> Result<(), String> {
    let settings = LogSettings {
        managed: ctx.managed_policy.clone(),
        os_user: ctx.os_user,
    };
    let path = dest.display().to_string();
    // With the redaction patterns unknown the path is not written.
    let shown = log_redactor(home, &settings)
        .map(|r| r.redact_text(&path).text)
        .unwrap_or_default();

    ctx.audit(&Occurrence::BackedUp {
        destination: &shown,
    })
    .map(drop)
    .map_err(|e| format!("the audit log took no entry for the backup, so it is removed: {e}"))
}

/// Verifies the copy at `dest`: its record, its derived artifacts and
/// its audit log's chain.
fn checked(dest: &Path, key: &PublicKey) -> Result<Report, String> {
    let report = backup::check(dest, key).map_err(|e| e.to_string())?;
    Log::new(dest.join("audit"))
        .verify()
        .map_err(|e| e.to_string())?;

    Ok(report)
}

/// Removes the directory a failed backup made, saying so when it cannot.
fn remove(dest: &Path, stderr: &mut dyn Write) {
    if let Err(e) = fs::remove_dir_all(dest) {
        let _ = writeln!(stderr, "parinn {OP}: remove {}: {e}", dest.display());
    }
}

/// Audits and counts a backup that failed.
fn count(ctx: &Context, kind: Kind, detail: &'static str, stderr: &mut dyn Write) {
    let occurrence = Occurrence::Degraded {
        kind,
        counter: Counter::BackupFailed,
        operation: OP,
        detail,
    };
    if let Err(e) = ctx.audit(&occurrence) {
        let _ = writeln!(stderr, "parinn {OP}: audit the failure: {e}");
    }
}

/// What the backup holds, for a person or as JSON.
fn said(asked: &Asked, dest: &Path, report: &Report) -> String {
    let path = dest.display().to_string();
    let (events, writers) = (report.events, report.writers);
    if asked.as_json {
        json!({"backup": path, "events": events, "writers": writers}).to_string()
    } else {
        format!("backed up {events} events of {writers} writers to {path}, verified")
    }
}

#[cfg(test)]
mod tests;
