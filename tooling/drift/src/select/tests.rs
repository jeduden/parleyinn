use std::fs;

use testkit::TempDir;

use super::*;
use crate::{
    Injection, cargo_lib_test, cargo_test, mdsmith, scenario, setup_tools, taplo_fmt, taplo_lint,
};

fn write(root: &Path, file: &str, body: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

/// A workspace: `review-run` depends on `review-gate`, which depends on
/// `review-eval` and dev-depends on `helper`; `review-run` dev-depends on
/// `testing`; `scenario` depends on nothing and `parinn` on
/// `review-eval`. The names are ones the read lists know.
fn tree() -> TempDir {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let deps = [
        "review-run",
        "review-gate",
        "review-eval",
        "helper",
        "testing",
        "scenario",
        "parinn",
    ]
    .map(|n| format!("{n} = {{ path = \"crates/{n}\" }}\n"))
    .concat();
    write(
        root,
        "Cargo.toml",
        &format!(
            "[workspace]\nmembers = [\"crates/*\", \"tooling/*\"]\n\n\
             [workspace.dependencies]\nserde = {{ version = \"1\", features = [\"derive\"] }}\n{deps}"
        ),
    );
    let manifest = |name: &str, body: &str| {
        write(
            root,
            &format!("crates/{name}/Cargo.toml"),
            &format!("[package]\nname = \"{name}\"\n{body}"),
        );
    };
    manifest(
        "review-run",
        "[dependencies]\n# a comment\nreview-gate.workspace = true\n\
         serde = { workspace = true, features = [\n  \"x\",\n] }\n\n\
         [dev-dependencies]\ntesting.workspace = true\nother = \"1\"\n\n\
         [lints]\nworkspace = true\n",
    );
    manifest(
        "review-gate",
        "[build-dependencies]\n\n[target.'cfg(unix)'.dependencies]\nreview-eval.workspace = true\n\n\
         [dev-dependencies]\nhelper.workspace = true\n",
    );
    for name in ["review-eval", "helper", "testing", "scenario"] {
        manifest(name, "");
    }
    manifest("parinn", "[dependencies]\nreview-eval.workspace = true\n");
    fs::create_dir_all(root.join("tooling")).unwrap();
    write(root, "features/a.feature", "  @ENG-24 @P0\n  Scenario: a\n");
    tmp
}

fn case(file: &'static str, check: Check) -> Case {
    Case {
        name: file,
        guards: "ENG-27",
        injection: Injection::replace(file, "a", "b"),
        check,
        want: "w",
        known_gap: false,
    }
}

/// The names of the cases a change to `paths` selects, each case named
/// for the file it injects.
fn selected(cases: Vec<Case>, paths: &[&str]) -> Vec<&'static str> {
    let tmp = tree();
    let paths: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
    affected(tmp.path(), cases, &paths)
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect()
}

#[test]
fn an_entry_is_a_path_a_directory_or_a_name_ending() {
    assert!(entry_matches("a/b.md", "a/b.md"));
    assert!(!entry_matches("a/b.md", "a/b.mdx"));
    assert!(entry_matches("a/", "a/b/c"));
    assert!(!entry_matches("a/", "ab"));
    assert!(entry_matches("*.md", "a/b.md"));
    assert!(!entry_matches("*.md", "a/b.rs"));
}

#[test]
fn a_case_is_selected_by_the_file_it_injects_or_leaves_changed() {
    let cases = || {
        let mut copy = case("docs/from.md", setup_tools());
        copy.injection = Injection::copy("docs/from.md", "docs/to.md");
        vec![
            case("docs/a.md", setup_tools()),
            copy,
            case("docs/z.md", mdsmith()),
        ]
    };

    assert_eq!(
        selected(cases(), &["docs/a.md"]),
        ["docs/a.md", "docs/z.md"]
    );
    assert_eq!(
        selected(cases(), &["docs/to.md"]),
        ["docs/from.md", "docs/z.md"]
    );
    assert!(selected(cases(), &[]).is_empty());
}

#[test]
fn a_path_no_list_holds_selects_every_case_and_a_held_one_does_not() {
    let cases = || {
        vec![
            case("docs/a.md", mdsmith()),
            case("scripts/b.sh", taplo_fmt()),
        ]
    };
    let all = ["docs/a.md", "scripts/b.sh"];

    assert_eq!(selected(cases(), &["docs/b.md"]), ["docs/a.md"]);
    assert_eq!(selected(cases(), &["new/thing.xyz"]), all);
    assert_eq!(selected(cases(), &["docs/b.md", "new/thing.xyz"]), all);
    // A check the lists do not know is always selected, and does not
    // make an unknown path known.
    let mut with_unknown = cases();
    with_unknown.push(case("u", Check::new("zizmor", &[])));
    assert_eq!(
        selected(with_unknown.clone(), &["docs/b.md"]),
        ["docs/a.md", "u"]
    );
    assert_eq!(selected(with_unknown, &["new/thing.xyz"]).len(), 3);
}

#[test]
fn a_global_path_selects_every_case() {
    for path in GLOBAL_FILES.into_iter().chain([
        "tooling/drift/src/lib.rs",
        ".cargo/config.toml",
        ".github/actions/a/action.yml",
    ]) {
        let cases = vec![case("docs/a.md", mdsmith())];

        assert_eq!(selected(cases, &[path]), ["docs/a.md"], "{path}");
    }
}

/// A case of each crate, and one that reads Markdown, which holds the
/// other paths of a change.
fn crate_cases() -> Vec<Case> {
    vec![
        case("run", cargo_lib_test("review-run", "x")),
        case("gate", cargo_lib_test("review-gate", "x")),
        case("eval", cargo_lib_test("review-eval", "x")),
        case("md", mdsmith()),
    ]
}

#[test]
fn a_cargo_check_is_selected_by_a_crate_its_package_is_built_from() {
    assert_eq!(
        selected(crate_cases(), &["crates/review-run/src/lib.rs"]),
        ["run"]
    );
    assert_eq!(
        selected(crate_cases(), &["crates/review-eval/src/lib.rs"]),
        ["run", "gate", "eval"]
    );
    assert_eq!(
        selected(crate_cases(), &["crates/testing/src/lib.rs"]),
        ["run"]
    );
    // A dev-dependency of a dependency is not built for the package.
    assert_eq!(
        selected(crate_cases(), &["crates/helper/src/lib.rs"]),
        ["gate"]
    );
}

#[test]
fn a_scenario_check_is_selected_by_the_core_it_starts() {
    let cases = vec![case("s", scenario("ENG-24")), case("md", mdsmith())];

    assert_eq!(selected(cases, &["crates/review-eval/src/lib.rs"]), ["s"]);
}

#[test]
fn a_scenario_check_is_selected_by_its_tag_in_a_changed_features_file() {
    let cases = || {
        vec![
            case("one", scenario("ENG-24")),
            case("two", scenario("ENG-26")),
        ]
    };

    assert_eq!(selected(cases(), &["features/a.feature"]), ["one"]);
    assert_eq!(
        selected(cases(), &["features/gone.feature"]),
        ["one", "two"]
    );
}

#[test]
fn a_tool_check_is_selected_by_what_it_reads() {
    let cases = || {
        vec![
            case("md", mdsmith()),
            case("fmt", taplo_fmt()),
            case("lint", taplo_lint()),
            case("sh", setup_tools()),
        ]
    };

    assert_eq!(selected(cases(), &[".mdsmith.yml"]), ["md"]);
    assert_eq!(selected(cases(), &["plan/x/spike.py"]), ["md"]);
    assert_eq!(
        selected(cases(), &[".taplo/schemas/cargo.json"]),
        ["fmt", "lint"]
    );
    assert_eq!(selected(cases(), &["a/b.toml"]), ["fmt", "lint"]);
    assert_eq!(selected(cases(), &["scripts/setup-tools.sh"]), ["sh"]);
}

#[test]
fn every_registered_check_has_a_read_list_and_no_list_holds_everything() {
    let root = testkit::repo_root();
    let tree = Tree::read(&root, &[]).unwrap();

    for case in crate::cases() {
        let list = tree.reads(&case).unwrap();
        assert!(
            !list.iter().any(|e| e == "*"),
            "{}: {}",
            case.name,
            case.check
        );
    }
}

#[test]
fn ordinary_changes_leave_cases_out_and_an_unknown_file_leaves_none() {
    let root = testkit::repo_root();
    let count = |path: &str| {
        affected(&root, crate::cases(), &[path.to_owned()])
            .unwrap()
            .len()
    };
    let all = crate::cases().len();

    for path in [
        "docs/use-cases/x.md",
        "plan/x/plan.md",
        "research/notes/x.md",
    ] {
        assert!(count(path) < all / 4, "{path}: {}", count(path));
    }
    assert_eq!(count("brand-new.xyz"), all);
}

#[test]
fn selection_fails_on_what_it_cannot_resolve() {
    let fails = |file: &str, body: &str, check: Check| {
        let tmp = tree();
        write(tmp.path(), file, body);
        affected(
            tmp.path(),
            vec![case("c", check)],
            &["docs/x.md".to_owned()],
        )
        .unwrap_err()
        .to_string()
    };
    let app = "crates/review-run/Cargo.toml";
    let named = "[package]\nname = \"review-run\"\n";
    let of_app = || cargo_test("review-run", "t", "x");

    for (body, want) in [
        ("[dependencies]\nnope.workspace = true\n", "nope"),
        ("[dependencies]\nlib = { path = \"../x\" }\n", "path"),
        (
            "[dependencies]\nl = { package = \"x\", version = \"1\" }\n",
            "package",
        ),
        ("[dependencies.x]\nworkspace = true\n", "dependencies.x"),
        ("[dependencies]\n???\n", "???"),
    ] {
        let err = fails(app, &format!("{named}{body}"), of_app());
        assert!(err.contains(want), "{err}");
    }
    assert!(fails(app, "[package]\n", of_app()).contains("names no package"));
    assert!(fails("Cargo.toml", "[workspace]\n", of_app()).contains("members"));
    let unknown = fails(app, named, cargo_test("ghost", "t", "x"));
    assert!(unknown.contains("ghost"), "{unknown}");
    let bare = fails(app, named, Check::new("cargo", &["test"]));
    assert!(bare.contains("names no package"), "{bare}");
}

#[test]
fn an_unreadable_file_is_an_error_that_keeps_its_cause() {
    let tmp = tree();
    fs::create_dir_all(tmp.path().join("features/dir.feature")).unwrap();

    let err = affected(tmp.path(), Vec::new(), &["features/dir.feature".to_owned()]).unwrap_err();

    assert!(err.to_string().contains("features/dir.feature"), "{err}");
    assert!(std::error::Error::source(&err).is_some());
    let unresolved = SelectError::Unresolved("x".to_owned());
    assert!(std::error::Error::source(&unresolved).is_none());
}

#[test]
fn a_missing_manifest_or_member_directory_is_an_error() {
    let fails = |root: &Path| affected(root, Vec::new(), &[]).unwrap_err().to_string();
    let tmp = TempDir::new().unwrap();

    assert!(fails(tmp.path()).contains("Cargo.toml"));
    write(
        tmp.path(),
        "Cargo.toml",
        "[workspace]\nmembers = [\"gone/*\"]\n",
    );
    assert!(fails(tmp.path()).starts_with("drift: gone: "));
}

#[test]
fn a_cargo_check_the_tables_do_not_know_reads_everything() {
    let tmp = tree();
    let read = Tree::read(tmp.path(), &[]).unwrap();

    for check in [cargo_test("review-run", "t", "x"), scenario("ENG-24")] {
        let known = read.reads(&case("c", check)).unwrap();
        assert!(!known.iter().any(|e| e == "*"));
    }
    for check in [cargo_test("parinn", "t", "x"), scenario("NEW-1")] {
        let unknown = read.reads(&case("c", check)).unwrap();
        assert!(unknown.iter().any(|e| e == "*"), "{unknown:?}");
    }
}

#[test]
fn a_features_directory_that_cannot_be_listed_is_an_error() {
    let tmp = tree();
    fs::remove_dir_all(tmp.path().join("features")).unwrap();
    assert!(Tree::read(tmp.path(), &[]).is_ok());
    write(tmp.path(), "features", "not a directory");

    let err = Tree::read(tmp.path(), &[]).err().unwrap();

    assert!(err.to_string().starts_with("drift: features: "), "{err}");
}
