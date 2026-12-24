//! Why a backup restore was not made (ADM-06): each failure's exit code,
//! what the audit log counts it as and what it tells the principal. What
//! `parinn verify` finds wrong with the copy or with the home, or would with
//! the copy's events in the home, is an integrity failure, exiting 3; every
//! other exits 1.

use std::error::Error;
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use administration::AdminError;
use administration::backup_restore::{NotCarriedOut, Refusal, Stopped};
use administration::verify::VerifyError;
use audit::AuditError;
use audit::entry::{Counter, Kind, Occurrence};
use store::{PayloadsLeft, Reinstate, SCHEMA_VERSION, StoreError};

use super::{OP, refusals, said};
use crate::event::inline;
use crate::refused_store::{is_refusal, occurrence};
use crate::verify_command::algorithm_refused;
use crate::{Context, EXIT_FAILURE, EXIT_INTEGRITY, failed, refused, refused_digest};

/// Why a backup restore was not made. Nothing is reinstated after any.
#[derive(Debug)]
pub(super) enum Failure {
    /// The copy's directory, as it was named, cannot be read.
    Unreadable { dir: PathBuf, source: io::Error },
    /// The redaction patterns the copy's path needs are unknown: why.
    Patterns(String),
    /// The audit log cannot hold the copy's path as it is.
    Unnameable,
    /// The directory holds no store at this path.
    NoStore(PathBuf),
    /// The copy's store cannot be opened, or is refused (ADM-05).
    Opened(StoreError),
    /// The copy does not pass verify.
    Copy(VerifyError),
    /// The copy's audit log does not pass verify, or cannot be read.
    Audit(AuditError),
    /// The copy's audit log holds no entry.
    NoEntry,
    /// This node's store or the copy's failed, or refused the plan.
    Stopped(AdminError),
    /// What the backup restore does could not be written.
    Unsaid(io::Error),
    /// The audit log took no entry for the start of the backup restore.
    Unrecorded(Box<dyn Error>),
    /// This home would not pass verify with the events of the copy in it.
    Home(VerifyError),
    /// This home does not pass verify as it is, whatever the copy holds.
    HomeItself(VerifyError),
    /// These causes came up since it was planned.
    RefusedSince(Vec<Refusal>),
    /// The copy does not hold this range as it did when it was planned.
    CopyChanged(Reinstate),
    /// The copy or this home's store failed while it was made.
    NotMade(AdminError),
}

impl Failure {
    /// Why the backup restore into the home at `root` was not carried out,
    /// once each payload it left there is said on `stderr`, audited and
    /// counted (I6).
    pub(super) fn not_carried_out(
        ctx: &Context,
        root: &Path,
        e: NotCarriedOut,
        own: impl FnOnce() -> Option<VerifyError>,
        stderr: &mut dyn Write,
    ) -> Self {
        if let Some(left) = &e.payloads_left {
            say_left(ctx, root, left, stderr);
        }

        Self::of(e.why, own)
    }

    /// What `why`, which stopped a backup restore under way, comes to.
    /// `own` is what verify finds in the home as it was left, asked only
    /// where the home would not have passed it.
    fn of(why: Stopped, own: impl FnOnce() -> Option<VerifyError>) -> Self {
        match why {
            Stopped::Refused(causes) => Self::RefusedSince(causes),
            Stopped::CopyChanged(range) => Self::CopyChanged(range),
            Stopped::Unverified(with_copy) => Self::of_home(with_copy, own()),
            Stopped::Failed(e) => Self::NotMade(e),
        }
    }

    /// Why nothing is reinstated in a home where verify finds `with_copy`
    /// wrong once the copy's events are in it, and `own` without them. What
    /// is wrong in the home itself is not laid on the copy; a home that
    /// cannot be read again says nothing of it.
    fn of_home(with_copy: VerifyError, own: Option<VerifyError>) -> Self {
        match own {
            Some(own) if !matches!(own, VerifyError::Store(_)) => Self::HomeItself(own),
            _ => Self::Home(with_copy),
        }
    }

    /// The exit code: 3 where verify finds something wrong with what it
    /// read.
    pub(super) fn code(&self) -> u8 {
        match self {
            Self::Copy(e) if !matches!(e, VerifyError::Store(_)) => EXIT_INTEGRITY,
            Self::Opened(e) if self.is_refused() || matches!(e, StoreError::Digest { .. }) => {
                EXIT_INTEGRITY
            }
            Self::Audit(AuditError::Broken { .. })
            | Self::NoEntry
            | Self::Home(_)
            | Self::HomeItself(_) => EXIT_INTEGRITY,
            _ => EXIT_FAILURE,
        }
    }

    /// Whether the copy's store is of a version or format this parinn
    /// does not open.
    fn is_refused(&self) -> bool {
        matches!(self, Self::Opened(e) if is_refusal(e))
    }

    /// What the audit log's entry says of it: its kind and its detail.
    pub(super) fn counted(&self) -> (Kind, &'static str) {
        match self {
            Self::Patterns(_) => (Kind::Failed, "the redaction patterns are unknown"),
            Self::Unnameable => (
                Kind::Rejected,
                "the audit log cannot hold the copy's path as it is",
            ),
            Self::NoStore(_) => (Kind::Rejected, "the directory holds no store"),
            Self::Opened(_) if self.is_refused() => (Kind::Rejected, "the copy's store is refused"),
            Self::Copy(VerifyError::Store(_)) | Self::Unreadable { .. } | Self::Opened(_) => {
                (Kind::Failed, "the copy could not be read")
            }
            Self::Copy(_) | Self::Audit(AuditError::Broken { .. }) | Self::NoEntry => {
                (Kind::Rejected, "the copy does not pass verify")
            }
            Self::Audit(_) => (Kind::Failed, "the copy could not be read"),
            Self::Unsaid(_) => (
                Kind::Failed,
                "what the backup restore does could not be written",
            ),
            Self::Unrecorded(_) => (Kind::Failed, "the audit log took no entry for its start"),
            Self::Stopped(_) | Self::NotMade(_) => {
                (Kind::Failed, "the copy could not be reinstated")
            }
            Self::Home(_) => (
                Kind::Rejected,
                "the home would not pass verify with the events of the copy in it",
            ),
            Self::HomeItself(_) => (Kind::Rejected, "the home does not pass verify as it is"),
            Self::RefusedSince(_) => (Kind::Rejected, "refused since it was planned"),
            Self::CopyChanged(_) => (Kind::Rejected, "the copy changed since it was planned"),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { dir, source } => {
                write!(f, "read the directory {}: {source}", dir.display())
            }
            Self::Patterns(why) => write!(f, "{why}: nothing is reinstated"),
            Self::Unnameable => f.write_str(
                "the audit log cannot hold this directory's path as it is, so a purge could \
                 not name the copy: move it to another directory",
            ),
            Self::NoStore(path) => write!(
                f,
                "no store at {}: name a directory parinn backup create wrote",
                path.display()
            ),
            Self::Opened(StoreError::Older { found }) => write!(
                f,
                "the copy's store is schema version {found}, older than this parinn's \
                 {SCHEMA_VERSION}, and no store is migrated before 1.0.0"
            ),
            Self::Opened(StoreError::Format { key, found }) => write!(
                f,
                "the copy's store records {key} {found:?}, which this parinn does not write"
            ),
            Self::Opened(e) => write!(f, "open the copy's store: {e}"),
            Self::Copy(VerifyError::Store(e)) => write!(f, "read the copy: {e}"),
            Self::Copy(e) => write!(
                f,
                "the copy does not pass verify, so nothing of it is reinstated: {e}{}",
                rebuilt_there(e)
            ),
            Self::Audit(e @ AuditError::Broken { .. }) => write!(
                f,
                "the copy's audit log does not pass verify, so nothing of the copy is \
                 reinstated: {e}"
            ),
            Self::Audit(e) => write!(f, "read the copy's audit log: {e}"),
            Self::NoEntry => f.write_str(
                "the copy's audit log holds no entry, and parinn backup create records each \
                 backup before it copies: nothing of the copy is reinstated",
            ),
            Self::Stopped(e) => write!(f, "nothing is reinstated: {e}"),
            Self::Unsaid(e) => write!(
                f,
                "the output cannot be written, so nothing is reinstated: {e}"
            ),
            Self::Unrecorded(e) => write!(
                f,
                "the audit log took no entry for the backup restore, so nothing is \
                 reinstated: {e}"
            ),
            Self::Home(e) => write!(
                f,
                "this home would not pass verify with the events of the copy in it, so \
                 nothing is reinstated: {e}"
            ),
            Self::HomeItself(e) => write!(
                f,
                "this home does not pass verify as it is, so nothing is reinstated in it: {e}"
            ),
            Self::RefusedSince(_) => {
                f.write_str("refused since it was planned, and nothing is reinstated")
            }
            Self::CopyChanged(range) => write!(
                f,
                "the copy changed since this backup restore was planned, so nothing is \
                 reinstated: run parinn backup restore again without --yes to see what the \
                 copy would bring now; it changed in {}:{}-{}",
                range.writer, range.first, range.last
            ),
            Self::NotMade(e) => write!(
                f,
                "the backup restore could not be made: {e}; run parinn backup restore again, \
                 which shows what of the copy this node still lacks"
            ),
        }
    }
}

/// Where to run the rebuild that `e`'s text asks for when it names a
/// derived artifact of the copy: one here does not touch the copy.
fn rebuilt_there(e: &VerifyError) -> &'static str {
    match e {
        VerifyError::Derived { .. }
        | VerifyError::DerivedWorktree { .. }
        | VerifyError::Index { .. } => " where the copy was taken, then take a new backup there",
        _ => "",
    }
}

impl Error for Failure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Unreadable { source, .. } | Self::Unsaid(source) => Some(source),
            Self::Opened(e) => Some(e),
            Self::Copy(e) | Self::Home(e) | Self::HomeItself(e) => Some(e),
            Self::Audit(e) => Some(e),
            Self::Stopped(e) | Self::NotMade(e) => Some(e),
            Self::Unrecorded(e) => Some(e.as_ref()),
            Self::Patterns(_)
            | Self::Unnameable
            | Self::NoStore(_)
            | Self::NoEntry
            | Self::RefusedSince(_)
            | Self::CopyChanged(_) => None,
        }
    }
}

impl From<VerifyError> for Failure {
    fn from(e: VerifyError) -> Self {
        Self::Copy(e)
    }
}

impl From<AuditError> for Failure {
    fn from(e: AuditError) -> Self {
        Self::Audit(e)
    }
}

impl From<AdminError> for Failure {
    fn from(e: AdminError) -> Self {
        Self::Stopped(e)
    }
}

/// Audits and counts that the backup restore was not made for `why` (I6),
/// says so on `stderr` and returns the exit code. Causes that came up since
/// the plan are each audited and counted under their own key.
pub(super) fn report(ctx: &Context, why: &Failure, stderr: &mut dyn Write) -> u8 {
    if let Failure::RefusedSince(causes) = why {
        refusals::causes(ctx, &why.to_string(), causes, stderr);
        return why.code();
    }
    let (kind, detail) = why.counted();
    let failure = Occurrence::Degraded {
        kind,
        counter: Counter::BackupRestoreFailed,
        operation: OP,
        detail,
    };
    if let Err(e) = ctx.audit(&failure) {
        let _ = writeln!(stderr, "parinn {OP}: audit the failure: {e}");
    }
    count_refusal(ctx, why, stderr);
    failed(OP, &inline(&why.to_string()), stderr);

    why.code()
}

/// Names each payload of `left`, content of the copy that no event is known
/// to name and that stays in the home at `root`, and audits and counts each.
/// An event may name one after all, where the store failed as it committed,
/// so none is to be deleted before verify passes without it.
fn say_left(ctx: &Context, root: &Path, left: &PayloadsLeft, stderr: &mut dyn Write) {
    let (hold, they, them) = if left.payloads.len() == 1 {
        ("holds", "it", "it")
    } else {
        ("hold", "they", "them")
    };
    let said = format!(
        "{} in {} {hold} content of the copy, as {they} could not be removed ({}): make this \
         backup restore again, which takes {them} in, or move {them} out of there and delete \
         {them} once parinn verify passes:",
        said::number(left.payloads.len(), "payload"),
        root.join("payloads").display(),
        left.why
    );
    failed(OP, &inline(&said), stderr);
    for name in &left.payloads {
        let _ = writeln!(stderr, "  {name}");
        let occurrence = Occurrence::Keyed {
            kind: Kind::Failed,
            counter: Counter::BackupRestoreFailed,
            operation: OP,
            detail: "content of the copy stays in this home in payload",
            key: name,
        };
        if let Err(e) = ctx.audit(&occurrence) {
            let _ = writeln!(stderr, "parinn {OP}: audit the failure: {e}");
        }
    }
}

/// Audits and counts what the copy holds that this parinn refuses in any
/// store, under the counter it has there: a store of another version or
/// format (ADM-05), a digest of a hash the store does not record (REC-31)
/// or a signature algorithm.
fn count_refusal(ctx: &Context, why: &Failure, stderr: &mut dyn Write) {
    match why {
        Failure::Copy(VerifyError::Digest { .. }) | Failure::Opened(StoreError::Digest { .. }) => {
            refused_digest(ctx, OP, stderr);
        }
        Failure::Copy(VerifyError::Algorithm { .. }) => {
            refused(ctx, OP, &algorithm_refused(OP), stderr);
        }
        _ if why.is_refused() => refused(ctx, OP, &occurrence(OP), stderr),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
