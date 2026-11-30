//! Repository identity (LANE-02) and the worktree match (REC-27), read
//! inside the core from a git clone's own files.
//!
//! The crate starts no program and opens no socket (I4, SEC-01): it
//! reads loose objects, packfiles, references, the index and the
//! worktree itself, and writes nothing, so it needs no `git` binary and
//! cannot be steered by a hostile clone's hooks or configuration.

#[cfg(target_os = "linux")]
mod attributes;
mod deadline;
mod default_branch_file;
mod delta;
mod error;
#[cfg(test)]
mod fixture;
mod fsio;
mod identity;
#[cfg(target_os = "linux")]
mod ignore;
#[cfg(target_os = "linux")]
mod index;
mod inflate;
mod locate;
mod loose;
mod object;
mod objects;
mod pack;
mod refs;
mod repo;
mod sha1;
#[cfg(target_os = "linux")]
mod tree_build;
mod user_git;
mod walk;
#[cfg(target_os = "linux")]
mod worktree;
mod worktree_match;

pub use deadline::Deadline;
pub use error::Error;
pub use identity::{CommitId, RepositoryIdentity, TreeId};
pub use locate::{Located, git_dir, locate, locate_within};
pub use user_git::UserGitConfig;
pub use worktree_match::{WorktreeMatch, WorktreeMatchState};

use std::path::Path;

use objects::Objects;
use repo::Repo;

/// The id git gives the commit whose object body is `body`: the SHA-1
/// of `commit <length>\0` and the body. A test builds a commit under
/// its real id with it.
#[must_use]
pub fn commit_object_id(body: &[u8]) -> CommitId {
    sha1::object_id("commit", body)
}

/// The root commit that names the repository whose git directory is
/// `git_dir`: the parentless commit with the lowest id among those
/// reachable from the default branch.
///
/// # Errors
///
/// See [`Error`].
pub fn root_commit(git_dir: &Path, deadline: &dyn Deadline) -> Result<Option<CommitId>, Error> {
    let repo = Repo::open(git_dir)?;
    let Some(tip) = refs::default_branch_tip(&repo, deadline)? else {
        return Ok(None);
    };
    let objects = Objects::open(&repo.objects_dir())?;
    let shallow = walk::read_shallow(&repo, walk::MAX_SHALLOW)?;
    walk::lowest_root(&objects, &shallow, tip, deadline, walk::MAX_COMMITS)
}

/// Every parentless commit reachable from the default branch of the
/// repository whose git directory is `git_dir`, the lowest id first: none
/// for a repository with no commit, or a shallow clone that reaches no
/// root. A commit the branch does not reach is not one of them, whatever
/// the clone holds.
///
/// # Errors
///
/// See [`Error`].
pub fn roots(git_dir: &Path, deadline: &dyn Deadline) -> Result<Vec<CommitId>, Error> {
    let repo = Repo::open(git_dir)?;
    let Some(tip) = refs::default_branch_tip(&repo, deadline)? else {
        return Ok(Vec::new());
    };
    let objects = Objects::open(&repo.objects_dir())?;
    let shallow = walk::read_shallow(&repo, walk::MAX_SHALLOW)?;
    walk::roots(&objects, &shallow, tip, deadline, walk::MAX_COMMITS)
}

/// Whether the clone whose git directory is `git_dir` holds the commit
/// `id`, loose or packed. The object is read and hashed: one that does
/// not hash to `id` is an error, and one that is not a commit is not a
/// commit the clone holds.
///
/// # Errors
///
/// See [`Error`].
pub fn has_commit(git_dir: &Path, id: &CommitId) -> Result<bool, Error> {
    let repo = Repo::open(git_dir)?;
    let object = Objects::open(&repo.objects_dir())?.read(id)?;
    Ok(object.is_some_and(|object| object.kind == object::Kind::Commit))
}

/// The identity of the repository whose git directory is `git_dir`.
///
/// # Errors
///
/// See [`Error`].
pub fn identity(git_dir: &Path, deadline: &dyn Deadline) -> Result<RepositoryIdentity, Error> {
    root_commit(git_dir, deadline).map(RepositoryIdentity::from_root)
}

/// The bytes of the file at `path`, `/`-separated parts from the tree's
/// top, in the tree of the default branch's tip of the clone whose git
/// directory is `git_dir`, read from the clone's objects alone, never
/// the worktree: the default branch's list of checks a planned check's
/// command names (REC-27). None when the branch has no commit, or `path`
/// names no regular file there: a symbolic link, a submodule, or a part
/// that is empty, `.` or `..` names none.
///
/// # Errors
///
/// See [`Error`]; [`Error::Deadline`] once `deadline` passes.
pub fn default_branch_file(
    git_dir: &Path,
    path: &str,
    deadline: &dyn Deadline,
) -> Result<Option<Vec<u8>>, Error> {
    default_branch_file::read(git_dir, path, deadline)
}

/// The worktree match (REC-27) of the worktree and git directory that
/// `located` names, as [`locate`] finds them: the checked-out commit, its
/// tree, and whether the worktree's tracked and non-ignored untracked
/// files are exactly that tree. `user` names the OS user's own git
/// configuration, which git reads beside the clone's: a setting there
/// that converts content, or a variable of the environment that makes
/// git read other configuration, leaves the match undecided, and the
/// ignore file it names is followed.
///
/// It is `unknown`, never `matches`, whenever it cannot be decided: an
/// error, a layout, setting or rule this crate does not follow, more
/// than 64 MiB to hash, or `deadline` passing. It follows no symbolic
/// link of the clone, enters no `.git` below the worktree's root, and
/// writes nothing.
#[must_use]
pub fn worktree_match(
    located: &Located,
    user: &UserGitConfig,
    deadline: &dyn Deadline,
) -> WorktreeMatch {
    worktree_match::of(located, user, deadline)
}

#[cfg(test)]
mod tests;
