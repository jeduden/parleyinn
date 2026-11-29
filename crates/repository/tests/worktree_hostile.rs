//! A hostile clone cannot make the worktree match (REC-27) say
//! `matches` falsely, stall it or send it outside the worktree (I2, I4,
//! I9): a FIFO where a file of the clone or the worktree belongs is
//! refused or compared by its type before it is opened, a symbolic link
//! is never followed, deep nesting and a passed deadline stop the walk,
//! and the match writes nothing.
//!
//! The tests build their repository with `git` and make FIFOs with
//! `mkfifo`; the crate under test starts no program. A machine without
//! `git` skips them, saying so. Every match runs on a thread under a
//! deadline, so one that blocks fails its test instead of hanging the
//! run.

#![cfg(target_os = "linux")]
#![expect(
    clippy::disallowed_types,
    reason = "a test builds its repository with git and its FIFOs with mkfifo; the crate under test starts no program"
)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

#[path = "support/git_world.rs"]
mod world;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use repository::{Error, UserGitConfig, WorktreeMatchState, locate, worktree_match};
use testkit::TempDir;
use world::World;

/// How long a match of a hostile clone may take before it counts as
/// stalled.
const PROMPT: Duration = Duration::from_secs(5);

fn mkfifo(path: &Path) {
    let mut child = Command::new("mkfifo").arg(path).spawn().unwrap();
    for _ in 0..2000 {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = child.kill();
    unreachable!("mkfifo did not finish");
}

/// The state of the worktree match of `dir`, read with the user's git
/// files `user` under `deadline`: its name and, when unknown, why; a
/// failure when it does not come back soon.
fn state_by(
    dir: &Path,
    user: UserGitConfig,
    deadline: impl Fn() -> bool + Send + 'static,
) -> (&'static str, Option<Error>) {
    let case = dir.display().to_string();
    let dir: PathBuf = dir.to_path_buf();
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let located = locate(&dir, None).unwrap().unwrap();
        let found = worktree_match(&located, &user, &deadline);
        let name = found.state.as_str();
        let why = match found.state {
            WorktreeMatchState::Unknown(e) => Some(e),
            _ => None,
        };
        let _ = send.send((name, why));
    });
    match receive.recv_timeout(PROMPT) {
        Ok(found) => found,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            panic!("the worktree match stalled on the hostile clone {case}")
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            panic!("the worktree match of {case} panicked; its message is above")
        }
    }
}

/// A deadline that passes once it has been asked more than `polls`
/// times, after `on_poll` has seen each ask's number.
fn after(polls: u32, on_poll: impl Fn(u32) + Send + 'static) -> impl Fn() -> bool + Send {
    let asked = Cell::new(0_u32);
    move || {
        asked.set(asked.get() + 1);
        on_poll(asked.get());
        asked.get() > polls
    }
}

/// The state of the worktree match of `dir`, with no user or system
/// git files, once the deadline has been asked `polls` times.
fn state(dir: &Path, polls: u32) -> (&'static str, Option<Error>) {
    let home = TempDir::new().unwrap();
    state_by(dir, user_files(home.path()), after(polls, |_| {}))
}

fn check(dir: &Path) -> (&'static str, Option<Error>) {
    state(dir, u32::MAX)
}

/// Asserts the match of `dir`, whose name says which case it is, is
/// unknown because the crate refused what it found.
fn refused(dir: &Path) {
    let (name, why) = check(dir);
    let case = dir.display();
    assert_eq!(name, "unknown", "{case}");
    assert!(
        matches!(why, Some(Error::Unsupported(_))),
        "{case}: {why:?}"
    );
}

/// A committed repository with a file at its root and one below it,
/// which matches.
fn clean(world: &World, name: &str) -> PathBuf {
    let repo = world.init(name);
    fs::create_dir_all(repo.join("src")).unwrap();
    fs::write(repo.join("src/lib.rs"), "fn x() {}\n").unwrap();
    world.commit(&repo, "a.txt", "alpha\n", "first");
    assert_eq!(check(&repo).0, "matches");
    repo
}

#[test]
fn a_fifo_in_the_clone_s_files_is_refused_and_never_waited_on() {
    let Some(world) = World::new() else { return };
    for rel in [
        ".git/HEAD",
        ".git/config",
        ".git/index",
        ".git/info/exclude",
        ".git/info/attributes",
        ".gitignore",
    ] {
        let repo = clean(&world, &format!("fifo-{}", rel.replace('/', "-")));
        let path = repo.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let _ = fs::remove_file(&path);
        mkfifo(&path);
        refused(&repo);
    }
}

#[test]
fn a_fifo_in_the_worktree_is_never_opened() {
    let Some(world) = World::new() else { return };
    let repo = clean(&world, "fifo-tracked");
    fs::remove_file(repo.join("a.txt")).unwrap();
    mkfifo(&repo.join("a.txt"));
    assert_eq!(check(&repo).0, "differs");
    let repo = clean(&world, "fifo-untracked");
    mkfifo(&repo.join("pipe"));
    refused(&repo);
}

#[test]
fn a_link_out_of_the_worktree_is_never_followed() {
    let Some(world) = World::new() else { return };
    let repo = clean(&world, "links");
    let outside = world.path("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::rename(repo.join("src"), outside.join("src")).unwrap();
    symlink(outside.join("src"), repo.join("src")).unwrap();
    assert_eq!(check(&repo).0, "differs");
    fs::remove_file(repo.join("src")).unwrap();
    fs::rename(outside.join("src"), repo.join("src")).unwrap();
    fs::write(outside.join("a.txt"), "alpha\n").unwrap();
    fs::remove_file(repo.join("a.txt")).unwrap();
    symlink(outside.join("a.txt"), repo.join("a.txt")).unwrap();
    assert_eq!(check(&repo).0, "differs");
    fs::remove_file(repo.join("a.txt")).unwrap();
    symlink("/dev/zero", repo.join("a.txt")).unwrap();
    assert_eq!(check(&repo).0, "differs");
}

#[test]
fn a_linked_rule_file_or_index_is_refused() {
    let Some(world) = World::new() else { return };
    let repo = clean(&world, "linked-rules");
    fs::write(world.path("rules"), "*\n").unwrap();
    symlink(world.path("rules"), repo.join(".gitignore")).unwrap();
    refused(&repo);
    let repo = clean(&world, "linked-index");
    let other = clean(&world, "other");
    fs::remove_file(repo.join(".git/index")).unwrap();
    symlink(other.join(".git/index"), repo.join(".git/index")).unwrap();
    refused(&repo);
}

#[test]
fn a_moved_worktree_or_a_nested_repository_is_refused() {
    let Some(world) = World::new() else { return };
    let repo = clean(&world, "moved");
    let elsewhere = world.path("elsewhere");
    world.git(
        &repo,
        &["config", "core.worktree", elsewhere.to_str().unwrap()],
    );
    refused(&repo);
    let repo = clean(&world, "nested");
    fs::create_dir_all(repo.join("vendor/.git")).unwrap();
    refused(&repo);
}

#[test]
fn deep_nesting_and_a_passed_deadline_stop_the_walk() {
    let Some(world) = World::new() else { return };
    let repo = clean(&world, "deep");
    fs::create_dir_all(repo.join("d/".repeat(300))).unwrap();
    let (name, why) = check(&repo);
    assert_eq!(name, "unknown");
    assert!(matches!(why, Some(Error::TooLarge(_))), "{why:?}");
    let repo = clean(&world, "slow");
    for polls in [0, 1, 2, 3] {
        let (name, why) = state(&repo, polls);
        assert_eq!(name, "unknown", "{polls}");
        assert!(matches!(why, Some(Error::Deadline)), "{why:?}");
    }
}

/// Every path under `dir`, a directory's included, with its bytes and
/// modification time.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut seen = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(path) = pending.pop() {
        let meta = fs::symlink_metadata(&path).unwrap();
        let bytes = if meta.is_dir() {
            pending.extend(fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            Vec::new()
        } else if meta.is_file() {
            fs::read(&path).unwrap()
        } else {
            Vec::new()
        };
        seen.insert(path, (bytes, meta.modified().unwrap()));
    }
    seen
}

/// Asserts that checking `repo` twice says `expected` and leaves every
/// path under it, a directory's included, as it was.
fn untouched(repo: &Path, expected: &str) {
    let before = snapshot(repo);
    assert_eq!(check(repo).0, expected);
    assert_eq!(check(repo).0, expected);
    let after = snapshot(repo);
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    for (path, stamp) in &before {
        assert_eq!(after.get(path), Some(stamp), "{}", path.display());
    }
}

#[test]
fn a_worktree_match_writes_nothing() {
    let Some(world) = World::new() else { return };
    let repo = clean(&world, "untouched");
    untouched(&repo, "matches");
    fs::write(repo.join("a.txt"), "ALPHA\n").unwrap();
    fs::write(repo.join("new.txt"), "untracked").unwrap();
    untouched(&repo, "differs");
}

/// The user's git files below `home`, the system's below `home/etc`,
/// with no variable of the environment set.
fn user_files(home: &Path) -> UserGitConfig {
    UserGitConfig::standard(home, &home.join("etc"), &|_| None)
}

#[test]
fn a_fifo_among_the_user_s_git_files_is_refused_and_never_waited_on() {
    let Some(world) = World::new() else { return };
    let repo = clean(&world, "fifo-user");
    for rel in [".gitconfig", ".config/git/attributes", ".config/git/ignore"] {
        let home = world.path(&format!("home-{}", rel.replace('/', "-")));
        let path = home.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        mkfifo(&path);
        let (name, why) = state_by(&repo, user_files(&home), after(u32::MAX, |_| {}));
        assert_eq!(name, "unknown", "{rel}");
        assert!(matches!(why, Some(Error::Unsupported(_))), "{rel}: {why:?}");
    }
}

/// A tracked file swapped for a FIFO at each step of a match. Swapped
/// before its directory is listed, it is a FIFO where a file is tracked
/// and differs; swapped after the listing and before it is read, its
/// open is refused, never waited on; swapped after it was read, the
/// match is of what was read. In that order, and nothing else.
#[test]
fn a_tracked_file_swapped_for_a_fifo_is_refused_and_never_waited_on() {
    let Some(world) = World::new() else { return };
    let repo = clean(&world, "fifo-swapped");
    let asked = Arc::new(AtomicU32::new(0));
    let counted = Arc::clone(&asked);
    let counting = after(u32::MAX, move |n| counted.store(n, Ordering::Relaxed));
    let user = user_files(&world.path("no-user"));
    assert_eq!(state_by(&repo, user.clone(), counting).0, "matches");
    let (file, fifo) = (repo.join("a.txt"), world.path("swap-fifo"));
    let mut phases = Vec::new();
    for at in 1..=asked.load(Ordering::Relaxed) {
        mkfifo(&fifo);
        let (from, to) = (fifo.clone(), file.clone());
        let swap = after(u32::MAX, move |n| {
            if n == at {
                fs::rename(&from, &to).unwrap();
            }
        });
        let found = state_by(&repo, user.clone(), swap);
        assert!(!fifo.exists(), "the swap at poll {at} never ran");
        fs::remove_file(&file).unwrap();
        fs::write(&file, "alpha\n").unwrap();
        phases.push(match found {
            ("differs", None) => 0,
            ("unknown", Some(Error::Unsupported("repository file that is not a regular file"))) => {
                1
            }
            ("matches", None) => 2,
            other => panic!("swapped at poll {at}: {other:?}"),
        });
    }
    assert!(phases.is_sorted(), "out of order: {phases:?}");
    assert!(phases.contains(&1), "no swap reached the open: {phases:?}");
}
