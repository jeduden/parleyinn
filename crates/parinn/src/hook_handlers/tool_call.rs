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
//! run's worktree is the `cwd` of the `SessionStart` hook observation an
//! MCP server took as its session binding (SEC-18), never anything the
//! tool call's hook input says.
//!
//! A call on a planned check's grammar whose state cannot be decided,
//! its list of checks unread among them, records `unknown`, never
//! `matches`, with the reason for its audit entry (I6); a call shown to
//! be no planned check's records nothing. Nothing here writes, opens a
//! socket or starts a program (I4). Every read of the worktree and its
//! clone goes through a [`Reader`], which asks the hook budget's
//! deadline before each step (ENG-03); a step already begun, such as
//! resolving the worktree's path, runs to its end.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use audit::entry::{Counter, Kind, Occurrence};
use hook::Hook;
use hook::input::HookInput;
use hook::planned_check::PlannedCheck;
use repository::{Deadline, Located, UserGitConfig};
use store::{Side, WorktreeMatch, WorktreeMatchState};

use crate::result_receipt::list::ListOfChecks;
use crate::result_receipt::planned::Planner;

/// A `Bash` tool call whose command reads as a planned check's. Its
/// `Debug` leaves the command out (ENG-05, PRV-08).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Call<'a> {
    pub(super) harness_session: &'a str,
    pub(super) tool_use_id: &'a str,
    /// The harness's agent id of the subagent that made it, a plain id;
    /// none for the main run's (REC-27, ASM-24).
    pub(super) agent_id: Option<&'a str>,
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
            .field("harness_session", &self.harness_session)
            .field("tool_use_id", &self.tool_use_id)
            .field("agent_id", &self.agent_id)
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
            Hook::PostToolUse | Hook::PostToolUseFailure => Side::After,
            _ => return None,
        };
        if input.tool_name.as_deref() != Some("Bash") {
            return None;
        }
        let command = input.command.as_deref()?;

        Some(Self {
            harness_session: input.session_id.as_deref()?,
            tool_use_id: input.tool_use_id.as_deref()?,
            agent_id: input.agent_id.as_deref(),
            side,
            command,
            planned: PlannedCheck::from_command(command)?,
            background: input.run_in_background == Some(true),
        })
    }
}

/// Why a worktree match was recorded `unknown`; each is audited under
/// `worktree_match_unknown` with its own detail (I6).
#[derive(Debug)]
pub(super) enum Unknown {
    /// The call runs in the background, so the worktree may change
    /// while it runs.
    Background,
    /// No `SessionStart` hook observation an MCP server took as its
    /// session binding names the run's worktree.
    NoSessionBinding,
    /// That hook observation's `cwd` could not be resolved.
    Unresolved,
    /// The run's worktree is in no git repository.
    NoRepository,
    /// The repository of the run's worktree could not be located.
    Unlocated,
    /// The OS user's home is not known, so neither is the git
    /// configuration git would read there.
    NoUserGitConfig,
    /// The default branch's list of checks could not be read, so whether
    /// the call is a planned check's is not known.
    ListUnread(repository::Error),
    /// The default branch has no commit, or no file at the list's path.
    NoList,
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
                "worktree match unknown: no SessionStart hook observation an MCP server took names the worktree"
            }
            Self::Unresolved => "worktree match unknown: the worktree could not be resolved",
            Self::NoRepository => "worktree match unknown: the worktree is in no git repository",
            Self::Unlocated => {
                "worktree match unknown: the worktree's repository could not be located"
            }
            Self::NoUserGitConfig => {
                "worktree match unknown: the OS user's git configuration is not known"
            }
            Self::ListUnread(e) if is_deadline(e) => {
                "worktree match unknown: the hook budget passed reading the list of checks"
            }
            Self::ListUnread(_) => {
                "worktree match unknown: the default branch's list of checks could not be read"
            }
            Self::NoList => {
                "worktree match unknown: the default branch holds no list of checks at its path"
            }
            Self::ListUnparsed => {
                "worktree match unknown: the default branch's list of checks does not parse"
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
    /// The worktree match to record, with why it is `unknown` when it is,
    /// and the root of the worktree it read, when located: what its
    /// worktree digest names (REC-28).
    Match(WorktreeMatch, Option<Unknown>, Option<PathBuf>),
}

/// What [`decide`] reads the run's worktree and its clone with, each
/// read under the hook budget's deadline (ENG-03): the file system in a
/// hook handler, a stand-in in a test.
pub(super) trait Reader {
    /// `worktree` with every symbolic link resolved.
    fn resolve(
        &self,
        worktree: &Path,
        deadline: &dyn Deadline,
    ) -> Result<PathBuf, repository::Error>;

    /// The repository `directory` is in, as [`repository::locate`]
    /// finds it, the search stopping before `ceiling`.
    fn locate(
        &self,
        directory: &Path,
        ceiling: Option<&Path>,
        deadline: &dyn Deadline,
    ) -> Result<Option<Located>, repository::Error>;

    /// The file at `path` of the default branch's tip, as
    /// [`repository::default_branch_file`] reads it.
    fn default_branch_file(
        &self,
        git_dir: &Path,
        path: &str,
        deadline: &dyn Deadline,
    ) -> Result<Option<Vec<u8>>, repository::Error>;

    /// The worktree match of `located`, as [`repository::worktree_match`]
    /// reads it.
    fn worktree_match(
        &self,
        located: &Located,
        user: &UserGitConfig,
        deadline: &dyn Deadline,
    ) -> repository::WorktreeMatch;
}

/// The file system, read as the `repository` crate reads it.
pub(super) struct OnDisk;

impl Reader for OnDisk {
    fn resolve(
        &self,
        worktree: &Path,
        deadline: &dyn Deadline,
    ) -> Result<PathBuf, repository::Error> {
        if deadline.expired() {
            return Err(repository::Error::Deadline);
        }
        fs::canonicalize(worktree).map_err(|source| repository::Error::Io {
            context: "the worktree",
            source,
        })
    }

    fn locate(
        &self,
        directory: &Path,
        ceiling: Option<&Path>,
        deadline: &dyn Deadline,
    ) -> Result<Option<Located>, repository::Error> {
        repository::locate_within(directory, ceiling, deadline)
    }

    fn default_branch_file(
        &self,
        git_dir: &Path,
        path: &str,
        deadline: &dyn Deadline,
    ) -> Result<Option<Vec<u8>>, repository::Error> {
        repository::default_branch_file(git_dir, path, deadline)
    }

    fn worktree_match(
        &self,
        located: &Located,
        user: &UserGitConfig,
        deadline: &dyn Deadline,
    ) -> repository::WorktreeMatch {
        repository::worktree_match(located, user, deadline)
    }
}

/// What the run's worktree is read with.
pub(super) struct Reading<'r> {
    /// The `cwd` of the `SessionStart` hook observation an MCP server
    /// took as the harness session's session binding, as recorded.
    pub(super) worktree: Option<&'r Path>,
    /// Where the search for the repository stops: the OS user's home.
    pub(super) ceiling: Option<&'r Path>,
    /// The OS user's own git configuration.
    pub(super) git_config: Option<&'r UserGitConfig>,
    pub(super) deadline: &'r dyn Deadline,
    pub(super) reader: &'r dyn Reader,
}

/// Decides `call` with `reading`: whether it is a planned check's, and
/// if so its worktree match.
pub(super) fn decide(call: &Call, reading: &Reading) -> Decided {
    let unknown_in = |why, root| {
        Decided::Match(
            matched(call, None, None, WorktreeMatchState::Unknown),
            Some(why),
            root,
        )
    };
    let located = match located(reading) {
        Ok(located) => located,
        Err(why) => return unknown_in(why, None),
    };
    let unknown = |why| unknown_in(why, Some(located.worktree.clone()));
    if !inside(call.planned.checks) {
        return Decided::NotPlanned { refused: true };
    }
    let listed = match reading.reader.default_branch_file(
        &located.git_dir,
        call.planned.checks,
        reading.deadline,
    ) {
        Ok(Some(listed)) => listed,
        Ok(None) => return unknown(Unknown::NoList),
        Err(e) => return unknown(Unknown::ListUnread(e)),
    };
    let Ok(list) = ListOfChecks::parse(&listed) else {
        return unknown(Unknown::ListUnparsed);
    };
    if !planned_by(call, &list) {
        return Decided::NotPlanned { refused: false };
    }
    if call.background {
        return unknown(Unknown::Background);
    }
    let Some(git_config) = reading.git_config else {
        return unknown(Unknown::NoUserGitConfig);
    };
    let found = reading
        .reader
        .worktree_match(&located, git_config, reading.deadline);
    let (state, why) = match found.state {
        repository::WorktreeMatchState::Matches => (WorktreeMatchState::Matches, None),
        repository::WorktreeMatchState::Differs => (WorktreeMatchState::Differs, None),
        repository::WorktreeMatchState::Unknown(e) => {
            (WorktreeMatchState::Unknown, Some(Unknown::Repository(e)))
        }
    };
    let commit_id = found.commit.as_ref().map(|c| c.as_str().to_owned());
    let tree_id = found.tree.as_ref().map(|t| t.as_str().to_owned());

    Decided::Match(
        matched(call, commit_id, tree_id, state),
        why,
        Some(located.worktree),
    )
}

/// The repository of the run's worktree `reading` names, or why it is
/// not known: the hook budget passing among them, as a read of the
/// clone's would.
fn located(reading: &Reading) -> Result<Located, Unknown> {
    let worktree = reading.worktree.ok_or(Unknown::NoSessionBinding)?;
    let resolved = reading
        .reader
        .resolve(worktree, reading.deadline)
        .map_err(|e| timed_out_or(e, Unknown::Unresolved))?;
    reading
        .reader
        .locate(&resolved, reading.ceiling, reading.deadline)
        .map_err(|e| timed_out_or(e, Unknown::Unlocated))?
        .ok_or(Unknown::NoRepository)
}

/// Why a read that failed with `e` leaves the match unknown: the hook
/// budget, when it passed, else `otherwise`.
fn timed_out_or(e: repository::Error, otherwise: Unknown) -> Unknown {
    if is_deadline(&e) {
        Unknown::Repository(e)
    } else {
        otherwise
    }
}

/// The worktree match of `call` with what was read.
fn matched(
    call: &Call,
    commit_id: Option<String>,
    tree_id: Option<String>,
    state: WorktreeMatchState,
) -> WorktreeMatch {
    WorktreeMatch {
        tool_use_id: call.tool_use_id.to_owned(),
        side: call.side,
        commit_id,
        tree_id,
        state,
        agent_id: call.agent_id.map(str::to_owned),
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
fn planned_by(call: &Call, list: &ListOfChecks) -> bool {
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
