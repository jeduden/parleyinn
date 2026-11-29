//! The worktree match (REC-27) against repositories the real `git`
//! builds: its commit and tree are compared with `git rev-parse`, and
//! its state with `git status --porcelain`, which is empty exactly when
//! the worktree matches. What the crate does not read, git can still
//! decide; there the crate must say `unknown`, never `matches`.
//!
//! The tests run `git` to build their repositories; the crate under
//! test starts no program. A machine without `git` skips them, saying
//! so. Every start is isolated to a temporary home (ENG-14).

#![cfg(target_os = "linux")]
#![expect(
    clippy::disallowed_types,
    reason = "a test builds its repositories with the git binary; the crate under test starts no program"
)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

#[path = "support/git_world.rs"]
mod world;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use repository::{
    CommitId, Error, TreeId, UserGitConfig, WorktreeMatch, WorktreeMatchState, locate,
    worktree_match,
};
use world::World;

/// The worktree match of the worktree `dir` is in, with the user's git
/// files of the world's home, which its git reads; it runs with no
/// system configuration, so the system's files are an empty directory's.
fn found(world: &World, dir: &Path) -> WorktreeMatch {
    let located = locate(dir, None).unwrap().unwrap();
    let home = world.home.path();
    let xdg = |name: &str| (name == "XDG_CONFIG_HOME").then(|| home.join(".config").into());
    let user = UserGitConfig::standard(home, &world.path("no-system"), &xdg);
    worktree_match(&located, &user, &|| false)
}

/// The worktree match of `dir`, asserted to agree with git: the same
/// commit and tree, and `matches` exactly when git reports nothing. It
/// is taken twice, before and after `git status` refreshes the index,
/// so both hashed and stat-trusted entries are compared.
fn agrees(world: &World, dir: &Path) -> &'static str {
    let before = found(world, dir);
    let status = world.git(dir, &["status", "--porcelain"]);
    let after = found(world, dir);
    let head = world.git(dir, &["rev-parse", "HEAD"]);
    let tree = world.git(dir, &["rev-parse", "HEAD^{tree}"]);
    for found in [&before, &after] {
        assert_eq!(
            found.commit.as_ref().map(CommitId::as_str),
            Some(head.trim())
        );
        assert_eq!(found.tree.as_ref().map(TreeId::as_str), Some(tree.trim()));
        match &found.state {
            WorktreeMatchState::Matches => assert!(status.is_empty(), "git reports {status}"),
            WorktreeMatchState::Differs => assert!(!status.is_empty(), "git reports nothing"),
            WorktreeMatchState::Unknown(e) => panic!("unknown where git decides: {e}"),
        }
    }
    assert_eq!(before.state.as_str(), after.state.as_str());
    after.state.as_str()
}

/// Asserts the worktree match of `dir` is `unknown` because of what the
/// crate refuses to read, not because a read failed.
fn unknown(world: &World, dir: &Path) {
    let found = found(world, dir);
    let refused = matches!(
        found.state,
        WorktreeMatchState::Unknown(Error::Unsupported(_))
    );
    assert!(refused, "{found:?}");
}

/// A repository with a file at its root and one below it, committed.
fn committed(world: &World, name: &str) -> std::path::PathBuf {
    let repo = world.init(name);
    fs::create_dir_all(repo.join("src/deep")).unwrap();
    fs::write(repo.join("src/deep/lib.rs"), "fn x() {}\n").unwrap();
    world.commit(&repo, "a.txt", "alpha\n", "first");
    repo
}

#[test]
fn a_committed_worktree_matches_and_an_edit_differs() {
    let Some(world) = World::new() else { return };
    let repo = committed(&world, "edit");
    assert_eq!(agrees(&world, &repo), "matches");
    fs::write(repo.join("a.txt"), "ALPHA\n").unwrap();
    assert_eq!(agrees(&world, &repo), "differs");
    world.git(&repo, &["checkout", "-q", "--", "a.txt"]);
    assert_eq!(agrees(&world, &repo), "matches");
    fs::remove_file(repo.join("src/deep/lib.rs")).unwrap();
    assert_eq!(agrees(&world, &repo), "differs");
}

#[test]
fn a_staged_change_differs() {
    let Some(world) = World::new() else { return };
    let repo = committed(&world, "staged");
    fs::write(repo.join("a.txt"), "staged\n").unwrap();
    world.git(&repo, &["add", "a.txt"]);
    assert_eq!(agrees(&world, &repo), "differs");
}

#[test]
fn untracked_files_differ_unless_ignored() {
    let Some(world) = World::new() else { return };
    let repo = committed(&world, "untracked");
    fs::write(repo.join("new.txt"), "new").unwrap();
    assert_eq!(agrees(&world, &repo), "differs");
    fs::remove_file(repo.join("new.txt")).unwrap();
    let rules = "/build/\nlogs/\n*.tmp\nsrc/gen\n";
    world.commit(&repo, ".gitignore", rules, "ignore");
    fs::create_dir_all(repo.join("src/sub")).unwrap();
    fs::write(repo.join("src/sub/.gitignore"), "/out/\n").unwrap();
    world.commit(&repo, "src/sub/kept.rs", "kept", "nested rules");
    for rel in [
        "build/x",
        "logs/y",
        "src/logs/z",
        "y.tmp",
        "src/gen",
        "src/sub/out/w",
    ] {
        let path = repo.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "ignored").unwrap();
    }
    fs::create_dir_all(repo.join("empty/inside")).unwrap();
    assert_eq!(agrees(&world, &repo), "matches");
    fs::create_dir_all(repo.join("out")).unwrap();
    fs::write(repo.join("out/w"), "not below src/sub").unwrap();
    assert_eq!(agrees(&world, &repo), "differs");
}

#[test]
fn modes_and_links_are_compared_as_git_stages_them() {
    let Some(world) = World::new() else { return };
    let repo = committed(&world, "modes");
    fs::write(repo.join("run.sh"), "#!/bin/sh\n").unwrap();
    fs::set_permissions(repo.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("a.txt", repo.join("near")).unwrap();
    symlink("/etc/passwd", repo.join("far")).unwrap();
    world.commit(&repo, "b.txt", "beta\n", "modes");
    assert_eq!(agrees(&world, &repo), "matches");
    fs::set_permissions(repo.join("run.sh"), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(agrees(&world, &repo), "differs");
    fs::set_permissions(repo.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_file(repo.join("near")).unwrap();
    symlink("b.txt", repo.join("near")).unwrap();
    assert_eq!(agrees(&world, &repo), "differs");
}

#[test]
fn a_detached_head_a_packed_clone_and_a_linked_worktree_match() {
    let Some(world) = World::new() else { return };
    let repo = committed(&world, "shapes");
    let first = world.git(&repo, &["rev-parse", "HEAD"]);
    world.commit(&repo, "a.txt", "second\n", "second");
    world.git(&repo, &["checkout", "-q", "--detach", first.trim()]);
    assert_eq!(agrees(&world, &repo), "matches");
    world.git(&repo, &["checkout", "-q", "main"]);
    world.git(&repo, &["gc", "-q", "--prune=now"]);
    assert_eq!(agrees(&world, &repo), "matches");
    let linked = world.path("linked");
    let target = linked.to_str().unwrap();
    world.git(&repo, &["worktree", "add", "-q", "-b", "other", target]);
    assert_eq!(agrees(&world, &linked), "matches");
    fs::write(linked.join("a.txt"), "changed in the linked worktree\n").unwrap();
    assert_eq!(agrees(&world, &linked), "differs");
    assert_eq!(agrees(&world, &repo), "matches");
}

#[test]
fn a_submodule_matches_uninitialized_and_is_unknown_checked_out() {
    let Some(world) = World::new() else { return };
    let library = committed(&world, "library");
    let repo = committed(&world, "super");
    let source = library.to_str().unwrap();
    world.git(&repo, &["submodule", "add", "-q", source, "lib"]);
    world.git(&repo, &["commit", "-q", "-m", "submodule"]);
    unknown(&world, &repo);
    let copy = world.path("copy");
    let from = repo.to_str().unwrap();
    world.git(
        &world.path(""),
        &["clone", "-q", from, copy.to_str().unwrap()],
    );
    assert_eq!(agrees(&world, &copy), "matches");
}

#[test]
fn what_the_crate_does_not_read_is_unknown_where_git_decides() {
    let Some(world) = World::new() else { return };
    let steps: [&[&str]; 5] = [
        &["update-index", "--index-version", "4"],
        &["update-index", "--split-index"],
        &["config", "core.autocrlf", "true"],
        &["sparse-checkout", "set", "src"],
        &["add", "-N", "-f", "planned.txt"],
    ];
    for (n, step) in steps.iter().enumerate() {
        let repo = committed(&world, &format!("unread-{n}"));
        fs::write(repo.join("planned.txt"), "planned").unwrap();
        fs::write(repo.join(".git/info/exclude"), "planned.txt\n").unwrap();
        world.git(&repo, step);
        unknown(&world, &repo);
    }
    let repo = committed(&world, "negation");
    world.commit(&repo, ".gitignore", "*.log\n!keep.log\n", "negation");
    unknown(&world, &repo);
}

#[test]
fn the_user_s_git_configuration_is_followed() {
    let Some(world) = World::new() else { return };
    let repo = committed(&world, "user-ignore");
    let ignore = world.path(".config/git/ignore");
    fs::create_dir_all(ignore.parent().unwrap()).unwrap();
    fs::write(&ignore, "*.log\n").unwrap();
    fs::write(repo.join("build.log"), "ignored by the user's rules").unwrap();
    assert_eq!(agrees(&world, &repo), "matches");
    fs::remove_file(&ignore).unwrap();
    assert_eq!(agrees(&world, &repo), "differs");
    let named = world.path("named-ignore");
    fs::write(&named, "*.log\n").unwrap();
    let path = named.to_str().unwrap();
    world.git(&repo, &["config", "--global", "core.excludesFile", path]);
    unknown(&world, &repo);
    world.git(
        &repo,
        &["config", "--global", "--unset", "core.excludesFile"],
    );
    world.git(&repo, &["config", "--global", "core.autocrlf", "true"]);
    unknown(&world, &repo);
}
