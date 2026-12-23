use std::fs;
use std::process::Command;

use testkit::TempDir;

use super::*;
use crate::{Injection, setup_tools};

fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

/// A repository of two commits, the second renaming `a.md` to
/// `b c.md`.
fn repo() -> TempDir {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    fs::write(root.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();
    fs::write(root.join("a.md"), "a\n").unwrap();
    git(root, &["init", "-q"]);
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "one"]);
    fs::rename(root.join("a.md"), root.join("b c.md")).unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-qm", "two"]);
    tmp
}

fn cases() -> Vec<Case> {
    ["a.md", "b c.md", "Cargo.toml"]
        .into_iter()
        .map(|file| Case {
            name: file,
            guards: "ENG-27",
            case_file: "",
            injection: Injection::replace(file, "a", "b"),
            check: setup_tools(),
            want: "w",
            known_gap: false,
        })
        .collect()
}

fn names(root: &Path, since: Option<&str>) -> Vec<&'static str> {
    select_since(root, cases(), since)
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect()
}

#[test]
fn an_unset_or_empty_base_selects_every_case() {
    let tmp = repo();
    let all = ["a.md", "b c.md", "Cargo.toml"];

    assert_eq!(names(tmp.path(), None), all);
    assert_eq!(names(tmp.path(), Some("")), all);
}

#[test]
fn a_base_selects_what_changed_since_it_both_names_of_a_rename() {
    let tmp = repo();

    assert_eq!(names(tmp.path(), Some("HEAD^1")), ["a.md", "b c.md"]);
    assert!(names(tmp.path(), Some("HEAD")).is_empty());
}

#[test]
fn a_git_failure_is_an_error_not_an_empty_change() {
    let tmp = repo();

    for since in ["no-such-revision", "--output=x"] {
        let err = select_since(tmp.path(), cases(), Some(since)).unwrap_err();

        assert!(err.to_string().contains("git diff"), "{err}");
    }
    assert!(!tmp.path().join("x").exists());
}

#[test]
fn a_git_that_cannot_start_is_an_error_that_keeps_its_cause() {
    let err = changed("no-such-git", Path::new("."), "HEAD").unwrap_err();

    assert!(err.to_string().starts_with("drift: git diff: "), "{err}");
    assert!(std::error::Error::source(&err).is_some());
}
