use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use testkit::TempDir;

use super::{WorktreeMatch, WorktreeMatchState, of};
use crate::fixture::index::index;
use crate::fixture::put_object;
use crate::index::{self, Entry, MAX_INDEX, REGULAR};
use crate::sha1::object_id;
use crate::tree_build::{self, Dir, nest};
use crate::worktree::stat_of;
use crate::{CommitId, Error, Located, UserGitConfig};

/// The id of the tree `dir` is.
fn tree_id(dir: &Dir<'_>) -> CommitId {
    tree_build::tree_id(dir, &|| false).unwrap()
}

/// A clone made in memory: a worktree with a `.git` directory.
struct Clone {
    dir: TempDir,
}

impl Clone {
    fn new() -> Self {
        let clone = Self {
            dir: TempDir::new().unwrap(),
        };
        fs::create_dir_all(clone.git().join("objects")).unwrap();
        clone
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn git(&self) -> PathBuf {
        self.root().join(".git")
    }

    fn put(&self, rel: &str, text: &str) {
        let path = self.root().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Stages `rels` as they are on disk and checks out a commit of the
    /// tree they make, on the branch `main`.
    fn commit(&self, rels: &[&str]) -> CommitId {
        let entries: Vec<Entry> = rels
            .iter()
            .map(|rel| {
                let path = self.root().join(rel);
                Entry {
                    path: rel.as_bytes().to_vec(),
                    mode: REGULAR,
                    id: object_id("blob", &fs::read(&path).unwrap()).to_bytes(),
                    stat: stat_of(&fs::metadata(&path).unwrap()),
                }
            })
            .collect();
        fs::write(self.git().join("index"), index(&entries)).unwrap();
        let tree = tree_id(&nest(&entries).unwrap());
        let id = self.put_commit(&tree);
        self.put(".git/HEAD", "ref: refs/heads/main\n");
        self.put(".git/refs/heads/main", &format!("{}\n", id.as_str()));
        id
    }

    fn put_commit(&self, tree: &CommitId) -> CommitId {
        let body = format!("tree {}\n\nm\n", tree.as_str());
        put_object(&self.git().join("objects"), "commit", body.as_bytes())
    }

    fn check(&self) -> WorktreeMatch {
        self.check_by(&|| false)
    }

    fn check_by(&self, deadline: &dyn Fn() -> bool) -> WorktreeMatch {
        let located = Located {
            worktree: self.root().to_path_buf(),
            git_dir: self.git(),
        };
        of(&located, &UserGitConfig::default(), &deadline)
    }
}

/// A clone whose worktree is its checked-out commit.
fn clean() -> (Clone, CommitId) {
    let clone = Clone::new();
    clone.put("a.txt", "alpha\n");
    clone.put("src/lib.rs", "fn x() {}\n");
    let id = clone.commit(&["a.txt", "src/lib.rs"]);
    (clone, id)
}

/// The tree the clone's index stages, which its commit names.
fn staged_tree(clone: &Clone) -> CommitId {
    let bytes = fs::read(clone.git().join("index")).unwrap();
    tree_id(&nest(&index::parse(&bytes, &|| false).unwrap()).unwrap())
}

fn unknown(found: &WorktreeMatch) -> &Error {
    match &found.state {
        WorktreeMatchState::Unknown(e) => e,
        other => panic!("expected unknown, found {other:?}"),
    }
}

#[test]
fn a_clean_worktree_matches_its_commit_and_tree() {
    let (clone, id) = clean();
    let found = clone.check();
    assert!(
        matches!(found.state, WorktreeMatchState::Matches),
        "{found:?}"
    );
    assert_eq!(found.state.as_str(), "matches");
    assert_eq!(found.commit, Some(id));
    assert_eq!(found.tree.unwrap().as_str(), staged_tree(&clone).as_str());
}

#[test]
fn an_edited_file_differs() {
    let (clone, _) = clean();
    clone.put("a.txt", "ALPHA\n");
    let found = clone.check();
    assert!(
        matches!(found.state, WorktreeMatchState::Differs),
        "{found:?}"
    );
    assert_eq!(found.state.as_str(), "differs");
}

#[test]
fn an_index_that_stages_another_tree_differs() {
    let (clone, _) = clean();
    let empty = clone.put_commit(&tree_id(&nest(&[]).unwrap()));
    clone.put(".git/refs/heads/main", &format!("{}\n", empty.as_str()));
    let found = clone.check();
    assert!(
        matches!(found.state, WorktreeMatchState::Differs),
        "{found:?}"
    );
    assert_eq!(found.commit, Some(empty));
    assert_eq!(
        found.tree.unwrap().as_str(),
        "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
    );
}

#[test]
fn a_detached_head_names_its_commit() {
    let (clone, id) = clean();
    clone.put(".git/HEAD", &format!("{}\n", id.as_str()));
    let found = clone.check();
    assert!(
        matches!(found.state, WorktreeMatchState::Matches),
        "{found:?}"
    );
    assert_eq!(found.commit, Some(id));
}

#[test]
fn no_commit_checked_out_is_unknown() {
    let clone = Clone::new();
    clone.put(".git/HEAD", "ref: refs/heads/main\n");
    let found = clone.check();
    assert!(matches!(unknown(&found), Error::Unsupported(_)));
    assert_eq!(found.state.as_str(), "unknown");
    assert_eq!(found.commit, None);
}

#[test]
fn a_commit_the_clone_lacks_or_that_is_no_commit_is_unknown() {
    let (clone, _) = clean();
    let absent = CommitId::from_bytes(&[7; 20]);
    clone.put(".git/HEAD", &format!("{}\n", absent.as_str()));
    let found = clone.check();
    assert!(matches!(unknown(&found), Error::Missing(_)));
    assert_eq!((found.commit, found.tree), (Some(absent), None));
    let blob = put_object(&clone.git().join("objects"), "blob", b"x");
    clone.put(".git/HEAD", &format!("{}\n", blob.as_str()));
    assert!(matches!(unknown(&clone.check()), Error::Corrupt(_)));
}

#[test]
fn an_index_being_written_missing_or_too_large_is_unknown() {
    let (clone, _) = clean();
    clone.put(".git/index.lock", "");
    assert!(matches!(unknown(&clone.check()), Error::Unsupported(_)));
    fs::remove_file(clone.git().join("index.lock")).unwrap();
    let index = clone.git().join("index");
    File::options()
        .write(true)
        .open(&index)
        .unwrap()
        .set_len(MAX_INDEX + 1)
        .unwrap();
    assert!(matches!(unknown(&clone.check()), Error::TooLarge(_)));
    fs::remove_file(&index).unwrap();
    assert!(matches!(unknown(&clone.check()), Error::Unsupported(_)));
}

#[test]
fn a_corrupt_index_is_unknown() {
    let (clone, _) = clean();
    let tree = staged_tree(&clone);
    clone.put(".git/index", "DIRC");
    let found = clone.check();
    assert!(matches!(unknown(&found), Error::Corrupt(_)));
    assert_eq!(found.tree.unwrap().as_str(), tree.as_str());
}

#[test]
fn a_setting_that_converts_content_is_unknown() {
    let (clone, _) = clean();
    clone.put(".git/config", "[core]\n\tautocrlf = true\n");
    assert!(matches!(unknown(&clone.check()), Error::Unsupported(_)));
}

#[test]
fn a_git_configuration_variable_set_is_unknown_naming_it() {
    let (clone, id) = clean();
    let home = TempDir::new().unwrap();
    let set = |name: &str| (name == "GIT_CONFIG_GLOBAL").then(|| OsString::from("/x"));
    let user = UserGitConfig::standard(home.path(), &home.path().join("etc"), &set);
    let located = Located {
        worktree: clone.root().to_path_buf(),
        git_dir: clone.git(),
    };
    let found = of(&located, &user, &|| false);
    let why = unknown(&found).to_string();
    assert!(why.ends_with("named by GIT_CONFIG_GLOBAL"), "{why}");
    assert_eq!(found.commit, Some(id));
}

#[test]
fn the_info_directory_s_rules_are_followed() {
    let (clone, _) = clean();
    clone.put("build.log", "untracked");
    assert!(matches!(clone.check().state, WorktreeMatchState::Differs));
    clone.put(".git/info/exclude", "*.log\n");
    assert!(matches!(clone.check().state, WorktreeMatchState::Matches));
    clone.put(".git/info/exclude", "!keep\n");
    assert!(matches!(unknown(&clone.check()), Error::Unsupported(_)));
    clone.put(".git/info/exclude", "");
    clone.put(".git/info/attributes", "* text\n");
    assert!(matches!(unknown(&clone.check()), Error::Unsupported(_)));
}

#[test]
fn a_deadline_passing_at_any_step_is_unknown() {
    let (clone, _) = clean();
    let asked = std::cell::Cell::new(0_u32);
    let found = clone.check_by(&|| {
        asked.set(asked.get() + 1);
        false
    });
    assert!(matches!(found.state, WorktreeMatchState::Matches));
    let steps = asked.get();
    assert!(
        steps >= 8,
        "the deadline is asked at each step, not {steps} times"
    );
    for after in 0..steps {
        let asked = std::cell::Cell::new(0_u32);
        let found = clone.check_by(&|| {
            asked.set(asked.get() + 1);
            asked.get() > after
        });
        assert!(matches!(unknown(&found), Error::Deadline), "{after}");
    }
}

#[test]
fn a_passed_deadline_is_unknown() {
    let (clone, _) = clean();
    let found = clone.check_by(&|| true);
    assert!(matches!(unknown(&found), Error::Deadline));
}

#[test]
fn a_git_directory_that_is_not_there_is_unknown() {
    let clone = Clone::new();
    fs::remove_dir_all(clone.git()).unwrap();
    let found = clone.check();
    assert!(matches!(unknown(&found), Error::Io { .. }));
    assert_eq!(found.commit, None);
}

/// Puts `src` back where a swap took it, and whether a swap did.
fn unswap(clone: &Clone) -> bool {
    let (link, real) = (clone.root().join("src"), clone.root().join("src.real"));
    let swapped = real.exists();
    if swapped {
        fs::remove_file(&link).unwrap();
        fs::rename(&real, &link).unwrap();
    }
    swapped
}

/// A directory swapped for a link at any step is never followed: the
/// link to a directory that would match is seen as a link and differs,
/// or, swapped after its directory was listed and before it is held
/// open, it has changed while read and is unknown. Nothing else.
#[test]
fn a_directory_swapped_for_a_link_during_the_walk_is_never_followed() {
    let (clone, _) = clean();
    clone.put("src/lib.rs", "fn y() {}\n");
    let outside = TempDir::new().unwrap();
    fs::write(outside.path().join("lib.rs"), "fn x() {}\n").unwrap();
    let asked = std::cell::Cell::new(0_u32);
    let found = clone.check_by(&|| {
        asked.set(asked.get() + 1);
        false
    });
    assert!(
        matches!(found.state, WorktreeMatchState::Differs),
        "{found:?}"
    );
    assert!(asked.get() >= 8, "the walk polled {} times", asked.get());
    let (mut differs, mut changed) = (0, 0);
    for at in 1..=asked.get() {
        let polls = std::cell::Cell::new(0_u32);
        let found = clone.check_by(&|| {
            polls.set(polls.get() + 1);
            if polls.get() == at {
                fs::rename(clone.root().join("src"), clone.root().join("src.real")).unwrap();
                std::os::unix::fs::symlink(outside.path(), clone.root().join("src")).unwrap();
            }
            false
        });
        assert!(unswap(&clone), "the swap at poll {at} never ran");
        match found.state {
            WorktreeMatchState::Differs => differs += 1,
            WorktreeMatchState::Unknown(Error::Changed) => changed += 1,
            other => panic!("swapped at poll {at}: {other:?}"),
        }
    }
    assert!(
        differs > 0 && changed > 0,
        "{differs} differ, {changed} changed"
    );
}
