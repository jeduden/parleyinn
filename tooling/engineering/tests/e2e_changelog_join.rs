//! End to end: the built `changelog-join` executable against a checkout
//! in a temporary directory.

use std::fs;
use std::path::Path;
use std::process::Command;

use testkit::TempDir;

fn changelog_join(root: &Path, args: &[&str]) -> std::io::Result<std::process::Output> {
    Command::new(env!("CARGO_BIN_EXE_changelog-join"))
        .args(args)
        .current_dir(root)
        .output()
}

#[test]
fn joins_the_entry_files_into_a_release_section_and_removes_them() {
    let dir = TempDir::new().unwrap();
    let entry = dir.path().join("docs/changelog/2612220000-one.md");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::write(&entry, "---\nsummary: One.\n---\n# One\n\n- One.\n").unwrap();
    fs::write(
        dir.path().join("CHANGELOG.md"),
        "# Changelog\n\n## Unreleased\n",
    )
    .unwrap();

    let out = changelog_join(dir.path(), &["v1.2.3", "1 January 2027"]).unwrap();

    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        fs::read_to_string(dir.path().join("CHANGELOG.md")).unwrap(),
        "# Changelog\n\n## Unreleased\n\n## v1.2.3, 1 January 2027\n\n- One.\n"
    );
    assert!(!entry.exists());
}

#[test]
fn refuses_a_command_line_without_a_version_and_a_date() {
    let dir = TempDir::new().unwrap();

    let out = changelog_join(dir.path(), &[]).unwrap();

    assert_eq!(out.status.code(), Some(2));
    assert!(out.stderr.starts_with(b"usage: changelog-join"), "{out:?}");
}
