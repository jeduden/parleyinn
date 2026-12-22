use std::fs;

use super::*;

const EMPTY: &str =
    "# Changelog\n\n## Unreleased\n\nEntries are in files.\n\n## v0.1.0, 1 May 2026\n\n- old\n";
const ENTRY: &str = "---\nsummary: >-\n  A thing.\n---\n# A thing\n\n- A thing\n  goes on.\n\n  And on.\n- Another.\n";
const NAMED: &str = "docs/changelog/2601010000-a-thing.md";

fn checkout(files: &[(&str, &str)]) -> (testkit::TempDir, Checkout) {
    let dir = testkit::TempDir::new().unwrap();
    for (name, body) in files {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    let c = Checkout::new(dir.path());

    (dir, c)
}

fn found(files: &[(&str, &str)]) -> Vec<String> {
    problems(&checkout(files).1)
}

#[test]
fn entries_in_their_own_files_are_no_problem() {
    assert_eq!(
        found(&[(CHANGELOG, EMPTY), (NAMED, ENTRY)]),
        Vec::<String>::new()
    );
}

#[test]
fn a_changelog_with_no_entry_files_is_no_problem() {
    assert_eq!(found(&[(CHANGELOG, EMPTY)]), Vec::<String>::new());
}

#[test]
fn an_entry_under_unreleased_is_told_where_to_go() {
    for item in ["- new", "* new", "1. new", "  - nested"] {
        let body = EMPTY.replace("Entries are in files.", item);

        let got = found(&[(CHANGELOG, &body)]);

        assert_eq!(got.len(), 1, "{item}: {got:?}");
        assert!(got[0].starts_with("CHANGELOG.md:5: "), "{}", got[0]);
        assert!(got[0].contains("docs/changelog/<YYMMDDHHMM>-<slug>.md"));
        assert!(got[0].contains("`summary:`"));
        assert!(got[0].contains("`- ` bullets"));
    }
}

#[test]
fn a_changelog_with_no_unreleased_section_is_a_problem() {
    assert_eq!(
        found(&[(CHANGELOG, "# Changelog\n")]),
        ["CHANGELOG.md has no `## Unreleased` section"]
    );
}

#[test]
fn a_checkout_with_no_changelog_is_a_problem() {
    let got = found(&[]);

    assert!(got[0].starts_with("read CHANGELOG.md: "), "{got:?}");
}

#[test]
fn a_badly_named_entry_is_a_problem() {
    for name in [
        "a-thing.md",
        "260101000-a.md",
        "26010100000-a.md",
        "2601010000.md",
        "2601010000-.md",
        "2601010000-A.md",
        "2601010000-a.txt",
        "26010100x0-a.md",
    ] {
        let path = format!("{DIR}/{name}");

        let got = found(&[(CHANGELOG, EMPTY), (&path, ENTRY)]);

        assert_eq!(got.len(), 1, "{name}: {got:?}");
        assert!(got[0].starts_with(&format!("{path}: ")), "{}", got[0]);
        assert!(got[0].contains("<YYMMDDHHMM>-<slug>.md"), "{}", got[0]);
    }
}

#[test]
fn an_entry_with_no_bullet_is_a_problem() {
    let got = found(&[(CHANGELOG, EMPTY), (NAMED, "# A thing\n")]);

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].starts_with(&format!("{NAMED}: holds no `- ` bullet")));
}

#[test]
fn text_the_join_would_drop_is_a_problem() {
    for body in [
        "# A thing\n\nProse.\n\n- A thing.\n",
        "# A thing\n\n- A thing.\n\nProse.\n",
        "# A thing\n\n- A thing.\n\n## More\n",
    ] {
        let got = found(&[(CHANGELOG, EMPTY), (NAMED, body)]);

        assert_eq!(got.len(), 1, "{body:?}: {got:?}");
        assert!(got[0].contains("is no `- ` bullet"), "{}", got[0]);
    }
}

#[test]
fn a_directory_that_cannot_be_read_is_a_problem() {
    let got = found(&[(CHANGELOG, EMPTY), (DIR, "a file")]);

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].starts_with("list docs/changelog: "), "{}", got[0]);
}

#[test]
fn an_entry_that_cannot_be_read_is_a_problem() {
    let (dir, c) = checkout(&[(CHANGELOG, EMPTY)]);
    fs::create_dir_all(dir.path().join(NAMED)).unwrap();

    let got = problems(&c);

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].starts_with(&format!("read {NAMED}: ")), "{}", got[0]);
}

fn text(c: &Checkout) -> String {
    c.read_raw(CHANGELOG).unwrap()
}

#[test]
fn a_release_joins_the_entries_newest_first_and_removes_their_files() {
    let older = "---\nsummary: x\n---\n\n# Older\n\n- Older.\n\n";
    let (dir, c) = checkout(&[
        (CHANGELOG, EMPTY),
        (NAMED, older),
        ("docs/changelog/2602010000-b.md", ENTRY),
    ]);

    assert_eq!(join(&c, "v0.2.0", "2 June 2026"), Ok(()));

    assert_eq!(
        text(&c),
        "# Changelog\n\n## Unreleased\n\nEntries are in files.\n\n\
         ## v0.2.0, 2 June 2026\n\n\
         - A thing\n  goes on.\n\n  And on.\n- Another.\n- Older.\n\n\
         ## v0.1.0, 1 May 2026\n\n- old\n"
    );
    assert_eq!(fs::read_dir(dir.path().join(DIR)).unwrap().count(), 0);
    assert_eq!(problems(&c), Vec::<String>::new());
}

#[test]
fn the_first_release_is_written_at_the_end() {
    let first = "# Changelog\n\n## Unreleased\n\nEntries are in files.\n";
    let (_dir, c) = checkout(&[(CHANGELOG, first), (NAMED, "- A.\n")]);

    assert_eq!(join(&c, "v0.1.0", "1 May 2026"), Ok(()));

    assert_eq!(
        text(&c),
        format!("{first}\n## v0.1.0, 1 May 2026\n\n- A.\n")
    );
}

#[test]
fn a_join_that_cannot_be_whole_changes_nothing() {
    let bad = "- A.\n\nProse.\n";
    for (files, version, want) in [
        (vec![(CHANGELOG, EMPTY)], "v0.2.0", "holds no entry"),
        (
            vec![(CHANGELOG, EMPTY), (NAMED, ENTRY)],
            "v0.1.0",
            "already has a section for v0.1.0",
        ),
        (
            vec![(CHANGELOG, EMPTY), (NAMED, bad)],
            "v0.2.0",
            "is no `- ` bullet",
        ),
    ] {
        let (dir, c) = checkout(&files);

        let got = join(&c, version, "2 June 2026").unwrap_err();

        assert!(got.contains(want), "{got}");
        assert_eq!(text(&c), EMPTY);
        assert_eq!(dir.path().join(NAMED).exists(), files.len() > 1);
    }
}

#[cfg(unix)]
#[test]
fn a_changelog_that_cannot_be_written_keeps_the_entries() {
    let (dir, c) = checkout(&[(CHANGELOG, EMPTY), (NAMED, ENTRY)]);
    let changelog = dir.path().join(CHANGELOG);
    let mut read_only = fs::metadata(&changelog).unwrap().permissions();
    read_only.set_readonly(true);
    fs::set_permissions(&changelog, read_only).unwrap();
    // Root writes a read-only file, so there is nothing to refuse.
    if fs::OpenOptions::new().write(true).open(&changelog).is_ok() {
        return;
    }

    let got = join(&c, "v0.2.0", "2 June 2026").unwrap_err();

    assert!(got.starts_with("write CHANGELOG.md: "), "{got}");
    assert!(dir.path().join(NAMED).exists());
}

fn ran(c: &Checkout, args: &[&str]) -> (u8, String) {
    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    let mut err = Vec::new();
    let code = run(&c.root, &args, &mut err);

    (code, String::from_utf8(err).unwrap())
}

#[test]
fn the_command_joins_with_a_version_and_a_date() {
    let (_dir, c) = checkout(&[(CHANGELOG, EMPTY), (NAMED, ENTRY)]);

    assert_eq!(ran(&c, &["v0.2.0", "2 June 2026"]), (0, String::new()));

    assert!(text(&c).contains("## v0.2.0, 2 June 2026"));
}

#[test]
fn the_command_says_how_it_is_called_and_why_it_failed() {
    let (_dir, c) = checkout(&[(CHANGELOG, EMPTY)]);

    for args in [&["v0.2.0"][..], &["0.2.0", "2 June 2026"], &["v0.2.0", " "]] {
        let (code, err) = ran(&c, args);

        assert_eq!(code, 2, "{args:?}");
        assert!(err.starts_with("usage: changelog-join vX.Y.Z"), "{err}");
    }
    let (code, err) = ran(&c, &["v0.2.0", "2 June 2026"]);
    assert_eq!(code, 1);
    assert!(err.starts_with("changelog-join: "), "{err}");
}
