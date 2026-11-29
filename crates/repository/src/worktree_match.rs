//! A worktree match (REC-27): the checked-out commit, its tree, and
//! whether the worktree's tracked and non-ignored untracked files are
//! exactly that tree.
//!
//! The answer is `matches` only when every check holds: the commit and
//! its tree are read, the index is one this crate reads in full, the
//! tree it implies is the commit's, and the walk finds every tracked
//! file as staged and no untracked file the ignore rules leave. Any
//! error, any setting, rule or layout this crate does not follow, and a
//! deadline or bound that passes, make it `unknown`, never `matches`.
//! Off Linux it is always `unknown`: the walk there could not hold a
//! directory open by a path that names it alone (SEC-18).

#[cfg(target_os = "linux")]
use std::{fs, io::Read, os::unix::fs::MetadataExt};

use crate::{CommitId, Deadline, Error, Located, TreeId, UserGitConfig};
#[cfg(target_os = "linux")]
use crate::{
    attributes,
    deadline::check,
    fsio::{open_below, read_limited},
    ignore::{self, Rules},
    index::{self, MAX_INDEX},
    object::Kind,
    objects::Objects,
    refs::{self, MAX_PACKED_REFS},
    repo::{self, MAX_CONFIG, Repo},
    tree_build, user_git,
    walk::tree_of,
    worktree::{MAX_RULES_FILE, Walk},
};

/// Whether a worktree is exactly its checked-out commit's tree.
#[derive(Debug)]
pub enum WorktreeMatchState {
    /// Every check held.
    Matches,
    /// The index stages another tree, a tracked file is not as staged,
    /// or an untracked file is not ignored.
    Differs,
    /// It could not be decided; the error says why, for a caller to
    /// count and audit (I6).
    Unknown(Error),
}

impl WorktreeMatchState {
    /// `matches`, `differs` or `unknown`.
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Matches => "matches",
            Self::Differs => "differs",
            Self::Unknown(_) => "unknown",
        }
    }
}

/// The content of a worktree match.
#[derive(Debug)]
pub struct WorktreeMatch {
    /// The checked-out commit, detached or on a branch; `None` when
    /// `HEAD` names none or could not be read.
    pub commit: Option<CommitId>,
    /// Its tree; `None` when the commit could not be read.
    pub tree: Option<TreeId>,
    /// Whether the worktree matches it.
    pub state: WorktreeMatchState,
}

/// The bytes of the index read between two asks of the deadline.
#[cfg(target_os = "linux")]
const INDEX_CHUNK: u64 = 1 << 20;

#[cfg(target_os = "linux")]
const NO_COMMIT: Error = Error::Unsupported("no commit checked out");

/// See [`crate::worktree_match`].
pub(crate) fn of(
    located: &Located,
    user: &UserGitConfig,
    deadline: &dyn Deadline,
) -> WorktreeMatch {
    let mut found = WorktreeMatch {
        commit: None,
        tree: None,
        state: WorktreeMatchState::Differs,
    };
    found.state = match decide(located, user, deadline, &mut found) {
        Ok(true) => WorktreeMatchState::Matches,
        Ok(false) => WorktreeMatchState::Differs,
        Err(e) => WorktreeMatchState::Unknown(e),
    };
    found
}

/// Whether the worktree matches, filling in the commit and the tree
/// as they are read.
#[cfg(target_os = "linux")]
fn decide(
    located: &Located,
    user: &UserGitConfig,
    deadline: &dyn Deadline,
    found: &mut WorktreeMatch,
) -> Result<bool, Error> {
    let repo = Repo::open(&located.git_dir)?;
    let config = read_limited(&repo.common_dir, "config", MAX_CONFIG)?.unwrap_or_default();
    repo::check_worktree_config(&String::from_utf8_lossy(&config))?;
    let commit = refs::resolve(&repo, "HEAD", deadline, MAX_PACKED_REFS)?.ok_or(NO_COMMIT)?;
    found.commit = Some(commit.clone());
    let tree = commit_tree(&repo, &commit, deadline)?;
    found.tree = Some(TreeId(tree.clone()));
    let (bytes, written) = read_index(&repo, deadline)?;
    let entries = index::parse(&bytes, deadline)?;
    let tracked = tree_build::nest(&entries)?;
    if tree_build::tree_id(&tracked, deadline)? != tree {
        return Ok(false);
    }
    let rules = rules(&repo, user)?;
    check(deadline)?;
    Walk::new(deadline, written, rules).root(&located.worktree, &tracked)
}

#[cfg(target_os = "linux")]
/// The tree of the commit `commit`, the deadline asked before the read
/// and after it.
fn commit_tree(repo: &Repo, commit: &CommitId, deadline: &dyn Deadline) -> Result<CommitId, Error> {
    check(deadline)?;
    let object = Objects::open(&repo.objects_dir())?
        .read(commit)?
        .ok_or_else(|| Error::Missing(commit.clone()))?;
    check(deadline)?;
    if object.kind != Kind::Commit {
        return Err(Error::Corrupt("object is not a commit"));
    }
    tree_of(&object.data)
}

/// The bytes of the index and when it was written, as (seconds,
/// nanoseconds), both of the one file opened, so a racy entry is judged
/// against the index it is in. Git keeps the low 32 bits of a time. It
/// is read a chunk at a time, the deadline asked before each.
#[cfg(target_os = "linux")]
fn read_index(repo: &Repo, deadline: &dyn Deadline) -> Result<(Vec<u8>, (u32, u32)), Error> {
    if fs::symlink_metadata(repo.head_dir.join("index.lock")).is_ok() {
        return Err(Error::Unsupported("index being written"));
    }
    let file =
        open_below(&repo.head_dir, "index")?.ok_or(Error::Unsupported("worktree with no index"))?;
    let meta = file.metadata().map_err(Error::io("the index"))?;
    let mut reader = file.take(MAX_INDEX + 1);
    let mut bytes = Vec::new();
    loop {
        check(deadline)?;
        let read = (&mut reader)
            .take(INDEX_CHUNK)
            .read_to_end(&mut bytes)
            .map_err(Error::io("the index"))?;
        if read == 0 {
            break;
        }
    }
    if bytes.len() as u64 > MAX_INDEX {
        return Err(Error::TooLarge("index"));
    }
    Ok((bytes, (meta.mtime() as u32, meta.mtime_nsec() as u32)))
}

/// The rules in force before the worktree's own: the user's, then those
/// of the repository's `info` directory, its attributes refused when
/// they may convert content.
#[cfg(target_os = "linux")]
fn rules(repo: &Repo, user: &UserGitConfig) -> Result<Rules, Error> {
    let mut rules = Rules::default();
    rules.push(b"", user_git::rules(user)?);
    if let Some(text) = read_limited(&repo.common_dir, "info/attributes", MAX_RULES_FILE)? {
        attributes::check(&text)?;
    }
    if let Some(text) = read_limited(&repo.common_dir, "info/exclude", MAX_RULES_FILE)? {
        rules.push(b"", ignore::parse(&text)?);
    }
    Ok(rules)
}

/// Off Linux the walk cannot hold a directory open by a path that names
/// it alone (see [`crate::fsio`]), so the match is never decided there.
#[cfg(not(target_os = "linux"))]
fn decide(
    _: &Located,
    _: &UserGitConfig,
    _: &dyn Deadline,
    _: &mut WorktreeMatch,
) -> Result<bool, Error> {
    Err(Error::Unsupported("worktree match on this platform"))
}

#[cfg(test)]
#[cfg(target_os = "linux")]
mod tests;
