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
