//! A `Bash` tool call's worktree match (REC-27, §9.1): whether the call
//! is a planned check's (ENG-42), and if so whether the run's worktree
//! matches its checked-out commit, before or after the call.
//!
//! A call counts as a planned check's only when its command equals
//! exactly the command `parinn result-receipt plan` gives for an entry
//! of the default branch's list of checks, its entry digest included:
//! the command is rebuilt from its own words and the entry the list
//! names, read from the clone's objects at the default branch's tip,
//! never through the worktree. The list's path is model-written text,
//! held to a relative path inside the repository (SEC-18, I8). The
//! run's worktree is the `cwd` of the session binding an MCP server
//! holds (SEC-18), never anything the tool call's hook input says.
//!
//! A planned check's call whose state cannot be decided records
//! `unknown`, never `matches`, with the reason for its audit entry (I6).
//! A call that is no planned check's records nothing, and so does one
//! whose list of checks cannot be read, as nothing shows it a planned
//! check's: that one is still counted and audited with its reason (I6).
//! Nothing here writes, opens a socket or starts a program (I4).

use std::fmt;

use std::fs;
use std::path::Path;

use audit::entry::{Counter, Kind, Occurrence};
use hook::Hook;
use hook::input::HookInput;
use hook::planned_check::PlannedCheck;
use repository::{Deadline, MatchState, UserGit};
use store::{Side, WorktreeMatch, WorktreeState};

use crate::result_receipt::list::CheckList;
use crate::result_receipt::planned::Planner;

/// A `Bash` tool call whose command reads as a planned check's. Its
/// `Debug` leaves the command out (ENG-05, PRV-08).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Call<'a> {
    pub(super) session: &'a str,
    pub(super) tool_use_id: &'a str,
    pub(super) side: Side,
    /// Its command, model-written text: compared, never kept (PRV-08).
    command: &'a str,
    planned: PlannedCheck<'a>,
    /// Whether it runs in the background.
    background: bool,
}

impl fmt::Debug for Call<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Call")
            .field("session", &self.session)
            .field("tool_use_id", &self.tool_use_id)
            .field("side", &self.side)
            .field("background", &self.background)
            .finish_non_exhaustive()
    }
}

impl<'a> Call<'a> {
    /// The call `input`, a `hook` handler's, names, when its tool is
    /// `Bash` and its command holds to a planned check's grammar; none
    /// for any other, whose handler records nothing and returns at once.
    pub(super) fn planned(hook: Hook, input: &'a HookInput) -> Option<Self> {
        let side = match hook {
            Hook::PreToolUse => Side::Before,
            Hook::PostToolUse => Side::After,
            _ => return None,
        };
        if input.tool_name.as_deref() != Some("Bash") {
            return None;
        }
        let command = input.command.as_deref()?;

        Some(Self {
            session: input.session_id.as_deref()?,
            tool_use_id: input.tool_use_id.as_deref()?,
            side,
            command,
            planned: PlannedCheck::from_command(command)?,
            background: input.run_in_background == Some(true),
        })
    }
}

/// Why a worktree match is `unknown`, recorded so or, before the call is
/// shown a planned check's, not recorded; each is audited under
/// `worktree_match_unknown` with its own detail (I6).
#[derive(Debug)]
pub(super) enum Unknown {
    /// The call runs in the background, so the worktree may change
    /// while it runs.
    Background,
    /// No session binding an MCP server took names the run's worktree.
    NoSessionBinding,
    /// The session binding's `cwd` could not be resolved.
    Unresolved,
    /// The run's worktree is in no git repository.
    NoRepository,
    /// The repository of the run's worktree could not be located.
    Unlocated,
    /// The OS user's home is not known, so neither is the git
    /// configuration git would read there.
    NoUserGit,
    /// The default branch's list of checks could not be read, so whether
    /// the call is a planned check's is not known.
    ListUnread(repository::Error),
    /// The default branch's list of checks does not parse.
    ListUnparsed,
    /// The clone or the worktree could not be read.
    Repository(repository::Error),
}

impl Unknown {
    /// Its audit entry, for the hook handler `operation`.
    pub(super) fn occurrence(&self, operation: &'static str) -> Occurrence<'static> {
        let kind = match self {
            Self::ListUnread(repository::Error::Deadline)
            | Self::Repository(repository::Error::Deadline) => Kind::TimedOut,
            Self::Background => Kind::Dropped,
            _ => Kind::Failed,
        };

        Occurrence::Degraded {
            kind,
            counter: Counter::WorktreeMatchUnknown,
            operation,
            detail: self.detail(),
        }
    }

    /// Its fixed text: no path, no byte of the clone.
    fn detail(&self) -> &'static str {
        match self {
            Self::Background => "worktree match unknown: the call runs in the background",
            Self::NoSessionBinding => {
                "worktree match not recorded: no session binding an MCP server took names the worktree"
            }
            Self::Unresolved => "worktree match not recorded: the worktree could not be resolved",
            Self::NoRepository => {
                "worktree match not recorded: the worktree is in no git repository"
            }
            Self::Unlocated => {
                "worktree match not recorded: the worktree's repository could not be located"
            }
            Self::NoUserGit => {
                "worktree match unknown: the OS user's git configuration is not known"
            }
            Self::ListUnread(e) if is_deadline(e) => {
                "worktree match not recorded: the hook budget passed reading the list of checks"
            }
            Self::ListUnread(_) => {
                "worktree match not recorded: the default branch's list of checks could not be read"
            }
            Self::ListUnparsed => {
                "worktree match not recorded: the default branch's list of checks does not parse"
            }
            Self::Repository(e) => repository_detail(e),
        }
    }
}

fn is_deadline(e: &repository::Error) -> bool {
    matches!(e, repository::Error::Deadline)
}

/// The fixed text of a read of the clone that failed with `e`.
fn repository_detail(e: &repository::Error) -> &'static str {
    match e {
        repository::Error::Io { .. } => "worktree match unknown: a file could not be read",
        repository::Error::Corrupt(_) | repository::Error::Missing(_) => {
            "worktree match unknown: the clone is corrupt or incomplete"
        }
        repository::Error::UnsupportedObjectFormat | repository::Error::Unsupported(_) => {
            "worktree match unknown: a layout or setting it does not follow"
        }
        repository::Error::Deadline => "worktree match unknown: the hook budget passed",
        repository::Error::TooLarge(_) => "worktree match unknown: a bound passed",
        repository::Error::Changed => "worktree match unknown: a file changed while it was read",
    }
}

/// What deciding a call found.
#[derive(Debug)]
pub(super) enum Decided {
    /// The call is no planned check's: nothing is recorded. `refused`
    /// says its list's path left the repository, which is audited
    /// (SEC-18).
    NotPlanned { refused: bool },
    /// Whether the call is a planned check's could not be decided:
    /// nothing is recorded, and why is audited (I6).
    Undecided(Unknown),
    /// The worktree match to record, with why it is `unknown` when it is.
    Recorded(WorktreeMatch, Option<Unknown>),
}

/// What the run's worktree is read with.
pub(super) struct Reading<'r> {
    /// The `cwd` of the harness session's session binding, as recorded.
    pub(super) worktree: Option<&'r Path>,
    /// Where the search for the repository stops: the OS user's home.
    pub(super) ceiling: Option<&'r Path>,
    /// The OS user's own git configuration.
    pub(super) user: Option<&'r UserGit>,
    pub(super) deadline: &'r dyn Deadline,
}

/// Decides `call` with `reading`: whether it is a planned check's, and
/// if so its worktree match.
pub(super) fn decide(call: &Call, reading: &Reading) -> Decided {
    let unknown =
        |why| Decided::Recorded(matched(call, None, None, WorktreeState::Unknown), Some(why));
    let Some(worktree) = reading.worktree else {
        return Decided::Undecided(Unknown::NoSessionBinding);
    };
    let Ok(resolved) = fs::canonicalize(worktree) else {
        return Decided::Undecided(Unknown::Unresolved);
    };
    let located = match repository::locate(&resolved, reading.ceiling) {
        Ok(Some(located)) => located,
        Ok(None) => return Decided::Undecided(Unknown::NoRepository),
        Err(_) => return Decided::Undecided(Unknown::Unlocated),
    };
    if !inside(call.planned.checks) {
        return Decided::NotPlanned { refused: true };
    }
    let listed = match repository::default_branch_file(
        &located.git_dir,
        call.planned.checks,
        reading.deadline,
    ) {
        Ok(Some(listed)) => listed,
        Ok(None) => return Decided::NotPlanned { refused: false },
        Err(e) => return Decided::Undecided(Unknown::ListUnread(e)),
    };
    let Ok(list) = CheckList::parse(&listed) else {
        return Decided::Undecided(Unknown::ListUnparsed);
    };
    if !planned_by(call, &list) {
        return Decided::NotPlanned { refused: false };
    }
    if call.background {
        return unknown(Unknown::Background);
    }
    let Some(user) = reading.user else {
        return unknown(Unknown::NoUserGit);
    };
    let found = repository::worktree_match(&located, user, reading.deadline);
    let (state, why) = match found.state {
        MatchState::Matches => (WorktreeState::Matches, None),
        MatchState::Differs => (WorktreeState::Differs, None),
        MatchState::Unknown(e) => (WorktreeState::Unknown, Some(Unknown::Repository(e))),
    };
    let commit = found.commit.as_ref().map(|c| c.as_str().to_owned());
    let tree = found.tree.as_ref().map(|t| t.as_str().to_owned());

    Decided::Recorded(matched(call, commit, tree, state), why)
}

/// The worktree match of `call` with what was read.
fn matched(
    call: &Call,
    commit: Option<String>,
    tree: Option<String>,
    state: WorktreeState,
) -> WorktreeMatch {
    WorktreeMatch {
        tool_use_id: call.tool_use_id.to_owned(),
        side: call.side,
        commit,
        tree,
        state,
    }
}

/// Whether `path` is a relative path inside the repository: not empty,
/// not absolute, and no part of it empty, `.` or `..` (SEC-18).
fn inside(path: &str) -> bool {
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Whether `call`'s command is exactly the command `plan` gives for the
/// entry of `list` that it names, its entry digest included (REC-27).
/// Words `plan` would refuse give no command, so none equals it.
fn planned_by(call: &Call, list: &CheckList) -> bool {
    let p = &call.planned;
    Planner::new(p.script, p.checks, p.program, p.os_user).is_ok_and(|planner| {
        list.checks
            .iter()
            .filter(|check| check.name == p.name)
            .filter_map(|check| planner.command(check).ok())
            .any(|command| command == call.command)
    })
}

#[cfg(test)]
pub(super) mod tests;
