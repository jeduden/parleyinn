//! The file-access report as it is written (ENG-48).

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

/// Why no pass of this run may be stored for reuse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    Failed,
    Killed,
    TimedOut,
    HandedOpenFile,
    ProcessLeftBehind,
    ServiceCall,
    IoUring,
    HandleOpen,
    SpecialFile,
    TracedItself,
    InputChanged,
    EarlierBuild,
    OtherCheckout,
    TraceUnreadable,
    EnvironmentUnreadable,
}

impl Reason {
    /// The name the report and the terminal give it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::Killed => "killed",
            Self::TimedOut => "timed-out",
            Self::HandedOpenFile => "handed-open-file",
            Self::ProcessLeftBehind => "process-left-behind",
            Self::ServiceCall => "service-call",
            Self::IoUring => "io-uring",
            Self::HandleOpen => "handle-open",
            Self::SpecialFile => "special-file",
            Self::TracedItself => "traced-itself",
            Self::InputChanged => "input-changed",
            Self::EarlierBuild => "earlier-build",
            Self::OtherCheckout => "other-checkout",
            Self::TraceUnreadable => "trace-unreadable",
            Self::EnvironmentUnreadable => "environment-unreadable",
        }
    }

    /// Whether this reason means the report may miss something.
    pub fn breaks_tracking(self) -> bool {
        !matches!(
            self,
            Self::Failed | Self::InputChanged | Self::OtherCheckout
        )
    }
}

/// One reason, and what showed it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct NotStored {
    pub reason: Reason,
    pub detail: String,
}

impl NotStored {
    pub fn new(reason: Reason, detail: impl Into<String>) -> Self {
        Self {
            reason,
            detail: detail.into(),
        }
    }
}

/// What a name led to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Absent,
    File,
    Folder,
    Link,
    Other,
}

/// What a name looked up or probed was found to be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    pub kind: Kind,
    pub mode: Option<u32>,
    /// A file's size, unless the report holds its digest.
    pub size: Option<u64>,
    pub target: Option<String>,
}

/// A program the check started, with what the kernel opened for it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Program {
    pub sha256: Option<String>,
    pub interpreter: Option<String>,
    pub loader: Option<String>,
}

/// What the check used of its own: it made or only wrote it, so it is
/// no input of the check.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Own {
    pub opened: BTreeSet<String>,
    pub names: BTreeMap<String, Found>,
    /// Each listed folder's entries the check made.
    pub folders: BTreeMap<String, BTreeSet<String>>,
}

/// The file-access report of one execution of a check.
#[derive(Debug, Default, Serialize)]
pub struct FileAccessReport {
    pub command: Vec<String>,
    /// Each variable asked for, with its value or `null` when unset.
    pub environment: BTreeMap<String, Option<String>>,
    /// Each file opened, with its digest where it has stable contents.
    pub opened: BTreeMap<String, Option<String>>,
    pub programs: BTreeMap<String, Program>,
    pub names: BTreeMap<String, Found>,
    pub folders: BTreeMap<String, BTreeSet<String>>,
    pub own: Own,
    /// Whether the tracking can be shown complete.
    pub complete: bool,
    pub not_stored: BTreeSet<NotStored>,
}

impl FileAccessReport {
    /// Notes one reason no pass may be stored.
    pub fn refuse(&mut self, reason: Reason, detail: impl Into<String>) {
        self.not_stored.insert(NotStored::new(reason, detail));
    }

    /// Settles `complete` from the reasons noted.
    pub fn finish(&mut self) {
        self.complete = !self.not_stored.iter().any(|n| n.reason.breaks_tracking());
    }
}

/// What a restricted check's report holds: it names no file, so no
/// input list can be taken from it.
#[derive(Debug, Serialize)]
pub struct RestrictedCheckReport<'a> {
    command: &'a [String],
    environment: &'a BTreeMap<String, Option<String>>,
    complete: bool,
    not_stored: &'a BTreeSet<NotStored>,
}

impl<'a> RestrictedCheckReport<'a> {
    pub fn of(report: &'a FileAccessReport) -> Self {
        Self {
            command: &report.command,
            environment: &report.environment,
            complete: report.complete,
            not_stored: &report.not_stored,
        }
    }
}

#[cfg(test)]
mod tests;
