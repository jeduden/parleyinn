use std::fs;

use testkit::TempDir;

use super::*;

fn write(root: &Path, file: &str, body: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

/// A repository with one requirement of each shape `trace` reports.
fn repo() -> TempDir {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    write(
        root,
        "docs/srs/05.md",
        "### REC-03\n\n- Pri: P0\n- Ver: T\n- Traces: I1, I6\n\nIt MUST keep every event.\n\n\
         ### REC-04\n\n- Ver: I\n\nIt MUST NOT drop one.\n",
    );
    write(
        root,
        "features/record.feature",
        "Feature: Record\n\n  @REC-03 @P0 @I1 @I6\n  Scenario Outline: Events are kept\n    \
         Given a store\n    When <n> events arrive\n    Then all are kept\n\n    \
         Examples:\n      | n |\n      | 1 |\n      | 2 |\n\n  \
         @REC-04 @pending\n  Scenario: Nothing is dropped\n    Given nothing bound\n",
    );
    write(
        root,
        "tooling/scenario/tests/bdd/record.rs",
        "#[given(\"a store\")]\nfn a_store() {}\n\n\
         #[when(regex = r\"^(\\d+) events arrive$\")]\nfn arrive() {}\n\n\
         #[then(\"all are kept\")]\nfn kept() {}\n",
    );
    write(
        root,
        "docs/adr/ADR-2601010000-store.md",
        "---\nid: ADR-2601010000\ntitle: The store\nstatus: accepted\n---\nKeeps REC-03.\n",
    );
    write(
        root,
        "docs/adr/ADR-2601010001-other.md",
        "---\nid: ADR-2601010001\ntitle: Other\nstatus: accepted\n---\nNothing.\n",
    );
    write(
        root,
        "plan/2601010000_store/plan.md",
        "---\nid: 2601010000\ntitle: \"Build the store\"\nstatus: \"🔳\"\n---\n# Build\n",
    );
    write(root, "plan/2601010000_store/phase-1.md", "Closes REC-03.\n");
    write(root, "plan/note.md", "REC-03 again.\n");

    dir
}

#[test]
fn a_requirement_prints_its_text_scenario_steps_adrs_and_plans() {
    let dir = repo();

    let got = trace(dir.path(), "REC-03").unwrap();

    assert_eq!(got, include_str!("testdata_rec_03.txt"));
}

#[test]
fn a_pending_scenario_and_an_unbound_step_say_so() {
    let dir = repo();

    let got = trace(dir.path(), "REC-04").unwrap();

    assert!(got.contains("REC-04\n"), "{got}");
    assert!(
        got.contains("Scenario (pending): features/record.feature:"),
        "{got}"
    );
    assert!(
        got.contains("  given nothing bound\n    no step definition\n"),
        "{got}"
    );
    assert!(got.ends_with("ADRs: none\nPlans: none\n"), "{got}");
}

#[test]
fn a_requirement_without_a_scenario_says_none() {
    let dir = repo();
    write(
        dir.path(),
        "docs/srs/06.md",
        "### REC-05\n\n- Ver: I\n\nIt MUST.\n",
    );

    let got = trace(dir.path(), "REC-05").unwrap();

    assert!(got.contains("\nScenario: none\n"), "{got}");
}

#[test]
fn an_unknown_id_is_an_error() {
    let dir = repo();

    let err = trace(dir.path(), "REC-99").unwrap_err();

    assert_eq!(err.to_string(), "no requirement has the id REC-99");
}

#[test]
fn a_read_failure_keeps_its_cause() {
    let dir = TempDir::new().unwrap();

    let err = trace(dir.path(), "REC-03").unwrap_err();

    assert!(std::error::Error::source(&err).is_some(), "{err}");
}

#[test]
fn a_pending_scenario_counts_the_rows_that_run() {
    let dir = repo();
    write(
        dir.path(),
        "features/record.feature",
        "Feature: Record\n\n  @REC-03 @pending\n  Scenario Outline: Events\n    \
         Given <n> events\n\n    @runs\n    Examples:\n      | n |\n      | 1 |\n",
    );

    let got = trace(dir.path(), "REC-03").unwrap();

    assert!(
        got.contains("Scenario (pending, 1 Examples rows run): "),
        "{got}"
    );
}

#[test]
fn every_failure_says_what_and_keeps_its_cause() {
    let broken = |file: &str, body: &str| {
        let dir = repo();
        write(dir.path(), file, body);
        trace(dir.path(), "REC-03").unwrap_err()
    };
    for (err, says) in [
        (broken("features/bad.feature", "nonsense"), "bad.feature"),
        (broken("docs/adr/bad.md", "no front matter\n"), "bad.md"),
    ] {
        assert!(err.to_string().contains(says), "{err}");
        assert!(std::error::Error::source(&err).is_some(), "{err}");
    }
    let dir = TempDir::new().unwrap();
    let spec = trace(dir.path(), "REC-03").unwrap_err();
    assert!(spec.to_string().contains("docs/srs"), "{spec}");
    assert!(std::error::Error::source(&Error::Unknown("REC-99".to_owned())).is_none());
}
