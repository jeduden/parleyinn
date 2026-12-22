use std::fs;

use testkit::TempDir;

use super::*;

fn write(root: &std::path::Path, file: &str, body: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

/// A repository with one requirement, one ADR file and one ADR the SRS
/// still writes as a bullet.
fn repo(known: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    write(
        root,
        "docs/srs/05.md",
        "- **ADR-01**: **Daemonless.**\n\n### REC-01\n\n- Pri: P0\n\nIt MUST keep.\n",
    );
    write(
        root,
        "docs/adr/ADR-2601010000-x.md",
        "---\nid: ADR-2601010000\ntitle: X\n---\n",
    );
    write(root, KNOWN, known);

    dir
}

#[test]
fn named_ids_are_read_whole_from_a_line() {
    assert_eq!(
        named("REC-01, @ENG-27 and [ADR-2601010000-x](ADR-2601010000-x.md) ADR-01..10"),
        [
            "REC-01",
            "ENG-27",
            "ADR-2601010000",
            "ADR-2601010000",
            "ADR-01"
        ]
    );
    // Not ids: a longer number, a longer word, a hyphenated prefix.
    assert!(named("REC-001 XREC-01 pre-REC-01 REC-01a UC-004 REC- ADR-x").is_empty());
}

#[test]
fn every_id_that_has_a_definition_resolves() {
    let dir = repo("");
    write(dir.path(), "README.md", "REC-01 ADR-01 ADR-2601010000\n");

    assert_eq!(unresolved(dir.path()).unwrap(), Vec::<String>::new());
}

#[test]
fn a_dangling_id_is_named_with_its_file_and_line() {
    let dir = repo("");
    write(dir.path(), "docs/a.md", "REC-01\nsee REC-99 and ADR-99\n");

    assert_eq!(
        unresolved(dir.path()).unwrap(),
        [
            "docs/a.md:2: ADR-99 does not resolve: no requirement or ADR has that id",
            "docs/a.md:2: REC-99 does not resolve: no requirement or ADR has that id",
        ]
    );
}

#[test]
fn history_and_build_output_are_not_read() {
    let dir = repo("");
    for skipped in ["plan", "research", "target", "node_modules", ".git"] {
        write(dir.path(), &format!("{skipped}/a.md"), "REC-99\n");
    }

    assert_eq!(unresolved(dir.path()).unwrap(), Vec::<String>::new());
}

#[test]
fn a_listed_id_is_let_through_and_a_stale_entry_is_refused() {
    let dir = repo("# retired\nREC-98 retired\nREC-01 wrong\nREC-97 gone\n");
    write(dir.path(), "docs/a.md", "REC-98 REC-01\n");

    assert_eq!(
        unresolved(dir.path()).unwrap(),
        [
            format!("{KNOWN}: REC-01 resolves now; remove it from the list"),
            format!("{KNOWN}: REC-97 is named nowhere; remove it from the list"),
        ]
    );
}

#[test]
fn a_repository_without_a_specification_is_an_error() {
    let dir = TempDir::new().unwrap();

    let err = unresolved(dir.path()).unwrap_err();

    assert!(std::error::Error::source(&err).is_some(), "{err}");
}

#[test]
fn a_repository_without_the_list_has_no_entries() {
    let dir = repo("");
    fs::remove_file(dir.path().join(KNOWN)).unwrap();

    assert_eq!(unresolved(dir.path()).unwrap(), Vec::<String>::new());
}

/// Each failure says what it could not read and keeps its cause.
#[test]
fn every_failure_says_what_and_keeps_its_cause() {
    let dir = repo("");
    fs::write(dir.path().join("docs/bad.md"), [0xff]).unwrap();
    let unreadable = unresolved(dir.path()).unwrap_err();
    let unlisted = markdown_under(&dir.path().join("absent")).unwrap_err();
    let dir = repo("");
    write(dir.path(), "docs/adr/bad.md", "no front matter\n");
    let record = unresolved(dir.path()).unwrap_err();
    let spec = unresolved(TempDir::new().unwrap().path()).unwrap_err();

    for (err, says) in [
        (unreadable, "bad.md: "),
        (unlisted, "absent: "),
        (record, "no front matter"),
        (spec, "docs/srs"),
    ] {
        assert!(err.to_string().contains(says), "{err}");
        assert!(std::error::Error::source(&err).is_some(), "{err}");
    }
}
