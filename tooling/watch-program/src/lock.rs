//! Starts a check that can open only the files of one list, through
//! Linux Landlock (ADR-2612231036).

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use crate::list::List;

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

/// What a check may open.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Allowed {
    /// Files it may read.
    pub read: BTreeSet<PathBuf>,
    /// Files it may read and start.
    pub run: BTreeSet<PathBuf>,
    /// Folders in which it may read and start every file: its own.
    pub own: BTreeSet<PathBuf>,
}

/// `path` with its links followed, if it leads to a file. A list never
/// opens a folder to the check.
fn file(path: &str) -> Option<PathBuf> {
    let path = fs::canonicalize(path).ok()?;
    path.is_file().then_some(path)
}

impl Allowed {
    /// The files `list` names that are there, and the folders `own`.
    pub fn of(list: &List, own: impl IntoIterator<Item = PathBuf>) -> Self {
        let run = list.programs.iter().flat_map(|(program, needed)| {
            [
                Some(program),
                needed.interpreter.as_ref(),
                needed.loader.as_ref(),
            ]
        });
        Self {
            read: list.opened.keys().filter_map(|p| file(p)).collect(),
            run: run.flatten().filter_map(|p| file(p)).collect(),
            own: own.into_iter().collect(),
        }
    }

    /// Every file of the list that was there.
    pub fn files(&self) -> impl Iterator<Item = &Path> {
        self.read.union(&self.run).map(PathBuf::as_path)
    }
}

/// Why a check was not started restricted.
#[derive(Debug)]
pub enum LockError {
    /// The kernel did not take the whole lock, so the check did not
    /// run.
    NotLocked(Option<Box<dyn std::error::Error + Send + Sync>>),
    /// The locked check could not be started.
    NotStarted(io::Error),
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotLocked(_) => "cannot lock the check to its files",
            Self::NotStarted(_) => "cannot start the locked check",
        })
    }
}

impl std::error::Error for LockError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotLocked(source) => source.as_deref().map(|e| e as _),
            Self::NotStarted(source) => Some(source),
        }
    }
}

/// Starts `command` able to open only what `allowed` holds. The lock
/// is taken by a thread of its own, which the check inherits it from,
/// so the watch program itself stays free.
pub fn spawn(allowed: &Allowed, command: &mut Command) -> Result<Child, LockError> {
    std::thread::scope(|scope| {
        let locked = scope.spawn(|| {
            restrict(allowed)?;
            command.spawn().map_err(LockError::NotStarted)
        });
        locked
            .join()
            .unwrap_or_else(|_| Err(LockError::NotLocked(None)))
    })
}

/// Restricts the calling thread, and all it starts, to `allowed`.
/// Every right is required: a kernel that would drop one is no lock.
#[cfg(target_os = "linux")]
fn restrict(allowed: &Allowed) -> Result<(), LockError> {
    use landlock::{
        AccessFs, BitFlags, CompatLevel, Compatible, PathBeneath, PathFd, Ruleset, RulesetAttr,
        RulesetCreated, RulesetCreatedAttr, RulesetStatus,
    };

    fn not_locked(e: impl std::error::Error + Send + Sync + 'static) -> LockError {
        LockError::NotLocked(Some(Box::new(e)))
    }

    fn add(
        ruleset: RulesetCreated,
        path: &Path,
        access: BitFlags<AccessFs>,
    ) -> Result<RulesetCreated, LockError> {
        let fd = PathFd::new(path).map_err(not_locked)?;
        ruleset
            .add_rule(PathBeneath::new(fd, access))
            .map_err(not_locked)
    }

    let read: BitFlags<AccessFs> = AccessFs::ReadFile.into();
    let run = AccessFs::ReadFile | AccessFs::Execute;
    let mut ruleset = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(run | AccessFs::Refer)
        .and_then(Ruleset::create)
        .map_err(not_locked)?;
    // `Refer` on the root keeps a rename from one folder to another
    // working: the kernel refuses one that would gain a right.
    ruleset = add(ruleset, Path::new("/"), AccessFs::Refer.into())?;
    for path in DEVICES.iter().chain(SYSTEM).map(Path::new) {
        if path.exists() {
            ruleset = add(ruleset, path, read)?;
        }
    }
    for path in &allowed.read {
        ruleset = add(ruleset, path, read)?;
    }
    for path in allowed.run.iter().chain(&allowed.own) {
        ruleset = add(ruleset, path, run)?;
    }
    let status = ruleset.restrict_self().map_err(not_locked)?;
    if status.ruleset == RulesetStatus::FullyEnforced {
        Ok(())
    } else {
        Err(LockError::NotLocked(None))
    }
}

/// Only Linux has the lock.
#[cfg(not(target_os = "linux"))]
fn restrict(_: &Allowed) -> Result<(), LockError> {
    Err(LockError::NotLocked(None))
}

#[cfg(test)]
mod tests;
