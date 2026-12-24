//! Starts a restricted check, which can read and start only the files
//! of one input list, through Linux Landlock (ADR-2612231036).

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use crate::reported::ReportedFiles;

/// The devices whose reads hold no file of the machine's.
const DEVICES: &[&str] = &[
    "/dev/null",
    "/dev/zero",
    "/dev/full",
    "/dev/urandom",
    "/dev/random",
    "/dev/tty",
];

/// The folders of the running system, which hold no file of the
/// machine's.
const SYSTEM: &[&str] = &["/proc", "/sys"];

/// What a check may read and start.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Allowed {
    /// Files it may read.
    pub read: BTreeSet<PathBuf>,
    /// Files it may read and start.
    pub run: BTreeSet<PathBuf>,
    /// Folders in which it may read and start every file: its own.
    pub own: BTreeSet<PathBuf>,
}

/// `path`, if it is the name of a file that is there. The report's names
/// have every link followed, so one that is, or lies behind, a link now
/// is not the file it recorded. An input list never opens a folder to
/// the check.
fn file(path: &str) -> Option<PathBuf> {
    let real = fs::canonicalize(path).ok()?;
    (real == Path::new(path) && real.is_file()).then_some(real)
}

impl Allowed {
    /// The files `files` holds a digest of that are there, and the
    /// folders `own`. One it holds no digest of is no fact of the input
    /// list: nothing compares its contents. An interpreter or loader
    /// goes by its own digest, whoever made the program that needs it.
    pub fn of(files: &ReportedFiles, own: impl IntoIterator<Item = PathBuf>) -> Self {
        let digested = |path: &&String| matches!(files.opened.get(*path), Some(Some(_)));
        let read = files.opened.keys().filter(digested);
        let programs = files.programs.iter().filter(|(_, p)| p.sha256.is_some());
        let programs = programs.map(|(path, _)| path);
        let needed = files.programs.values();
        let needed = needed.flat_map(|p| [&p.interpreter, &p.loader]).flatten();
        let run = programs.chain(needed.filter(digested));
        Self {
            read: read.filter_map(|p| file(p)).collect(),
            run: run.filter_map(|p| file(p)).collect(),
            own: own.into_iter().collect(),
        }
    }

    /// Every file of the input list that was there.
    pub fn files(&self) -> impl Iterator<Item = &Path> {
        self.read.union(&self.run).map(PathBuf::as_path)
    }
}

/// Why a restricted check was not started.
#[derive(Debug)]
pub enum RestrictError {
    /// The kernel did not take the whole lock, so the check did not
    /// run.
    NotRestricted(Option<Box<dyn std::error::Error + Send + Sync>>),
    /// The restricted check could not be started.
    NotStarted(io::Error),
}

impl fmt::Display for RestrictError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotRestricted(_) => "cannot restrict the check to its input list",
            Self::NotStarted(_) => "cannot start the restricted check",
        })
    }
}

impl std::error::Error for RestrictError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotRestricted(source) => source.as_deref().map(|e| e as _),
            Self::NotStarted(source) => Some(source),
        }
    }
}

/// Starts `command` able to read and start only what `allowed` holds.
/// The lock is taken by a thread of its own, which the check inherits
/// it from, so the watch program itself stays free.
pub fn spawn(allowed: &Allowed, command: &mut Command) -> Result<Child, RestrictError> {
    std::thread::scope(|scope| {
        let restricted = scope.spawn(|| {
            restrict(allowed)?;
            command.spawn().map_err(RestrictError::NotStarted)
        });
        restricted
            .join()
            .unwrap_or_else(|_| Err(RestrictError::NotRestricted(None)))
    })
}

/// Restricts the calling thread, and all it starts, to `allowed`.
/// Every right is required: a kernel that would drop one is no lock.
#[cfg(target_os = "linux")]
fn restrict(allowed: &Allowed) -> Result<(), RestrictError> {
    use landlock::{
        AccessFs, BitFlags, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset, RulesetAttr,
        RulesetCreated, RulesetCreatedAttr,
    };

    fn not_restricted(e: impl std::error::Error + Send + Sync + 'static) -> RestrictError {
        RestrictError::NotRestricted(Some(Box::new(e)))
    }

    fn add(
        ruleset: RulesetCreated,
        path: &Path,
        access: BitFlags<AccessFs>,
    ) -> Result<RulesetCreated, RestrictError> {
        let fd = PathFd::new(path).map_err(not_restricted)?;
        ruleset
            .add_rule(PathBeneath::new(fd, access))
            .map_err(not_restricted)
    }

    let read: BitFlags<AccessFs> = AccessFs::ReadFile.into();
    let run = AccessFs::ReadFile | AccessFs::Execute;
    let mut ruleset = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(run | AccessFs::Refer)
        .and_then(Ruleset::create)
        .map_err(not_restricted)?;
    // `Refer` on the root keeps a rename from one folder to another
    // working: the kernel refuses one that would gain a right.
    ruleset = add(ruleset, Path::new("/"), AccessFs::Refer.into())?;
    let system = DEVICES.iter().chain(SYSTEM).map(Path::new);
    for path in system.filter(|path| path.exists()) {
        ruleset = add(ruleset, path, read)?;
    }
    for path in &allowed.read {
        ruleset = add(ruleset, path, read)?;
    }
    for path in allowed.run.iter().chain(&allowed.own) {
        ruleset = add(ruleset, path, run)?;
    }
    let status = ruleset.restrict_self().map_err(not_restricted)?;
    enforced(status.ruleset)
}

/// Only a lock the kernel took whole is one.
#[cfg(target_os = "linux")]
fn enforced(status: landlock::RulesetStatus) -> Result<(), RestrictError> {
    if status == landlock::RulesetStatus::FullyEnforced {
        Ok(())
    } else {
        Err(RestrictError::NotRestricted(None))
    }
}

/// Only Linux has the lock.
#[cfg(not(target_os = "linux"))]
fn restrict(_: &Allowed) -> Result<(), RestrictError> {
    Err(RestrictError::NotRestricted(None))
}

#[cfg(test)]
mod tests;
