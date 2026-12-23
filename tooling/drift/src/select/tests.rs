use std::fs;

use testkit::TempDir;

use super::*;
use crate::{
    Injection, cargo_lib_test, cargo_test, clippy, mdsmith, scenario, setup_tools, taplo_fmt,
};

fn write(root: &Path, file: &str, body: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

/// A checkout with a features file, two step files and the tests of a
/// tooling package and a crate.
fn tree() -> TempDir {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    write(
        root,
        "features/a.feature",
        "Feature: a\n  @ENG-24 @P0\n  Scenario: a\n    Given a thing\n\n  \
         @ENG-26 @P0\n  Scenario: b\n    Given another thing\n",
    );
    write(
        root,
        "tooling/scenario/tests/bdd/one.rs",
        "#[given(regex = r\"^a thing$\")]\nfn a() {}\n",
    );
    write(
        root,
        "tooling/scenario/tests/bdd/more/two.rs",
        "#[given(\"another thing\")]\nfn b() {}\n",
    );
    write(root, "tooling/gate/src/x/tests.rs", "fn in_lib() {}\n");
    write(root, "crates/core/tests/t.rs", "fn in_target() {}\n");
    tmp
}

fn case(file: &'static str, check: Check) -> Case {
    Case {
        name: file,
        guards: "ENG-27",
        case_file: "tooling/drift/src/cases/a.rs",
        injection: Injection::replace(file, "a", "b"),
        check,
        want: "w",
        known_gap: false,
    }
}

/// The names of the cases a change to `paths` selects, each case named
/// for the file it injects.
fn selected_in(root: &Path, cases: Vec<Case>, paths: &[&str]) -> Vec<&'static str> {
    let paths: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
    affected(root, cases, &paths)
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect()
}

fn selected(cases: Vec<Case>, paths: &[&str]) -> Vec<&'static str> {
    selected_in(tree().path(), cases, paths)
}

#[test]
fn a_case_is_selected_by_the_file_it_injects_or_leaves_changed() {
    let cases = || {
        let mut copy = case("docs/from.md", mdsmith());
        copy.injection = Injection::copy("docs/from.md", "docs/to.md");
        vec![case("docs/a.md", mdsmith()), copy]
    };

    assert_eq!(selected(cases(), &["docs/a.md"]), ["docs/a.md"]);
    assert_eq!(selected(cases(), &["docs/from.md"]), ["docs/from.md"]);
    assert_eq!(selected(cases(), &["docs/to.md"]), ["docs/from.md"]);
    assert!(selected(cases(), &["docs/b.md", "new/thing.xyz"]).is_empty());
    assert!(selected(cases(), &[]).is_empty());
}

#[test]
fn a_changed_case_file_selects_the_cases_it_holds_alone() {
    let cases = || {
        let mut other = case("docs/b.md", mdsmith());
        other.case_file = "tooling/drift/src/cases/b.rs";
        vec![case("docs/a.md", mdsmith()), other]
    };

    assert_eq!(
        selected(cases(), &["tooling/drift/src/cases/b.rs"]),
        ["docs/b.md"]
    );
    assert!(selected(cases(), &["tooling/drift/src/cases/c.rs"]).is_empty());
}

#[test]
fn a_global_path_selects_every_case() {
    for path in GLOBAL_FILES.into_iter().chain([
        "tooling/drift/src/lib.rs",
        "tooling/drift/tests/suite.rs",
        ".cargo/config.toml",
        ".github/actions/a/action.yml",
    ]) {
        let cases = vec![case("docs/a.md", mdsmith())];

        assert_eq!(selected(cases, &[path]), ["docs/a.md"], "{path}");
    }
}

#[test]
fn a_scenario_check_is_selected_by_its_features_file_and_step_files() {
    let cases = || {
        vec![
            case("one", scenario("ENG-24")),
            case("two", scenario("ENG-26")),
        ]
    };

    assert_eq!(selected(cases(), &["features/a.feature"]), ["one", "two"]);
    assert_eq!(
        selected(cases(), &["tooling/scenario/tests/bdd/one.rs"]),
        ["one"]
    );
    assert_eq!(
        selected(cases(), &["tooling/scenario/tests/bdd/more/two.rs"]),
        ["two"]
    );
    assert!(selected(cases(), &["crates/core/src/lib.rs"]).is_empty());
}

#[test]
fn a_test_check_is_selected_by_the_file_holding_its_test() {
    let cases = || {
        vec![
            case("lib", cargo_lib_test("gate", "x::tests::in_lib")),
            case("target", cargo_test("core", "t", "in_target")),
            case("clippy", clippy("core")),
        ]
    };

    assert_eq!(selected(cases(), &["tooling/gate/src/x/tests.rs"]), ["lib"]);
    assert_eq!(selected(cases(), &["crates/core/tests/t.rs"]), ["target"]);
    assert!(selected(cases(), &["tooling/gate/src/x.rs"]).is_empty());
}

#[test]
fn a_script_check_is_selected_by_its_script_and_a_linter_by_none() {
    let cases = || {
        vec![
            case("sh", setup_tools()),
            case("md", mdsmith()),
            case("fmt", taplo_fmt()),
        ]
    };

    assert_eq!(selected(cases(), &["scripts/setup-tools.sh"]), ["sh"]);
    assert!(selected(cases(), &[".mdsmith.yml", ".taplo.toml"]).is_empty());
}

#[test]
fn a_check_whose_source_is_not_found_is_selected_by_any_change() {
    let cases = || {
        vec![
            case("tag", scenario("NEW-1")),
            case("test", cargo_test("core", "t", "gone")),
            case("tool", Check::new("zizmor", &[])),
            case("bare", Check::new("cargo", &["test"])),
            case("md", mdsmith()),
        ]
    };

    assert_eq!(
        selected(cases(), &["docs/x.md"]),
        ["tag", "test", "tool", "bare"]
    );
    assert!(selected(cases(), &[]).is_empty());
}

#[test]
fn a_step_no_definition_matches_leaves_the_scenario_selected() {
    let tmp = tree();
    fs::remove_file(tmp.path().join("tooling/scenario/tests/bdd/one.rs")).unwrap();
    let cases = vec![case("one", scenario("ENG-24"))];

    assert_eq!(selected_in(tmp.path(), cases, &["docs/x.md"]), ["one"]);
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_that_keeps_its_cause() {
    for path in ["features/dir.feature", "tooling/scenario/tests/bdd/dir.rs"] {
        let tmp = tree();
        // A directory stands where a file is expected, or a file where
        // a directory is.
        if path.starts_with("features/") {
            fs::create_dir_all(tmp.path().join(path)).unwrap();
        } else {
            fs::remove_dir_all(tmp.path().join("tooling/scenario/tests/bdd")).unwrap();
            write(tmp.path(), "tooling/scenario/tests/bdd", "");
        }

        let err = affected(tmp.path(), Vec::new(), &["x".to_owned()]).unwrap_err();

        assert!(err.to_string().starts_with("drift: "), "{err}");
        assert!(std::error::Error::source(&err).is_some());
    }
    let unresolved = SelectError::Unresolved("x".to_owned());
    assert!(std::error::Error::source(&unresolved).is_none());
}

#[test]
fn a_test_file_that_cannot_be_read_is_an_error() {
    let tmp = tree();
    fs::write(tmp.path().join("crates/core/tests/bad.rs"), [0xff]).unwrap();
    let cases = vec![case("t", cargo_test("core", "t", "in_target"))];

    let err = affected(tmp.path(), cases, &["x".to_owned()]).unwrap_err();

    assert!(err.to_string().contains("bad.rs"), "{err}");
}

#[test]
fn every_registered_check_has_a_source_the_selection_finds() {
    let root = testkit::repo_root();

    let left = affected(&root, crate::cases(), &["brand-new.xyz".to_owned()]).unwrap();

    let names: Vec<&str> = left.iter().map(|c| c.name).collect();
    assert_eq!(names, Vec::<&str>::new());
}

#[test]
fn every_registered_case_names_the_file_that_holds_it() {
    let root = testkit::repo_root();

    for case in crate::cases() {
        assert!(
            is_case_file(case.case_file),
            "{}: {}",
            case.name,
            case.case_file
        );
        let body = fs::read_to_string(root.join(case.case_file)).unwrap();
        assert!(!body.is_empty(), "{}", case.case_file);
    }
}
