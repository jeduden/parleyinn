use testkit::TempDir;

use super::*;
use crate::{Injection, cargo_test, mdsmith, scenario, setup_tools, taplo_fmt, taplo_lint};

fn write(root: &Path, file: &str, body: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

/// A workspace: `app` depends on `lib`, which depends on `base` and
/// dev-depends on `helper`; `app` dev-depends on `testing`; `scenario`
/// depends on nothing and `parinn` on `base`.
fn tree() -> TempDir {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let deps = [
        "app", "lib", "base", "helper", "testing", "scenario", "parinn",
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
        "app",
        "[dependencies]\n# a comment\nlib.workspace = true\n\
         serde = { workspace = true, features = [\n  \"x\",\n] }\n\n\
         [dev-dependencies]\ntesting.workspace = true\nother = \"1\"\n\n\
         [lints]\nworkspace = true\n",
    );
    manifest(
        "lib",
        "[build-dependencies]\n\n[target.'cfg(unix)'.dependencies]\nbase.workspace = true\n\n\
         [dev-dependencies]\nhelper.workspace = true\n",
    );
    for name in ["base", "helper", "testing", "scenario"] {
        manifest(name, "");
    }
    manifest("parinn", "[dependencies]\nbase.workspace = true\n");
    fs::create_dir_all(root.join("tooling")).unwrap();
    write(root, "features/a.feature", "  @ENG-1 @P0\n  Scenario: a\n");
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
fn a_case_is_selected_by_the_file_it_injects_or_leaves_changed() {
    let cases = || {
        let mut copy = case("docs/from.md", mdsmith());
        copy.injection = Injection::copy("docs/from.md", "docs/to.md");
        vec![case("docs/a.md", mdsmith()), copy]
    };

    assert_eq!(selected(cases(), &["docs/a.md"]), ["docs/a.md"]);
    assert_eq!(selected(cases(), &["docs/from.md"]), ["docs/from.md"]);
    assert_eq!(selected(cases(), &["docs/to.md"]), ["docs/from.md"]);
    assert!(selected(cases(), &["docs/other.md"]).is_empty());
    assert!(selected(cases(), &[]).is_empty());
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

#[test]
fn a_cargo_check_is_selected_by_a_crate_its_package_is_built_from() {
    let cases = || {
        vec![
            case("app", cargo_test("app", "t", "x")),
            case("lib", cargo_test("lib", "t", "x")),
            case("base", cargo_test("base", "t", "x")),
        ]
    };

    assert_eq!(selected(cases(), &["crates/app/src/lib.rs"]), ["app"]);
    assert_eq!(
        selected(cases(), &["crates/base/src/lib.rs"]),
        ["app", "lib", "base"]
    );
    assert_eq!(selected(cases(), &["crates/testing/src/lib.rs"]), ["app"]);
    // A dev-dependency of a dependency is not built for the package.
    assert_eq!(selected(cases(), &["crates/helper/src/lib.rs"]), ["lib"]);
}

#[test]
fn a_scenario_check_is_selected_by_the_core_it_starts() {
    let cases = vec![case("s", scenario("ENG-1"))];

    assert_eq!(selected(cases, &["crates/base/src/lib.rs"]), ["s"]);
}

#[test]
fn a_scenario_check_is_selected_by_its_tag_in_a_changed_features_file() {
    let cases = || {
        vec![
            case("one", scenario("ENG-1")),
            case("two", scenario("ENG-10")),
        ]
    };

    assert_eq!(selected(cases(), &["features/a.feature"]), ["one"]);
    assert_eq!(
        selected(cases(), &["features/gone.feature"]),
        ["one", "two"]
    );
}

#[test]
fn a_tool_check_is_selected_by_its_configuration() {
    let cases = || {
        vec![
            case("md", mdsmith()),
            case("fmt", taplo_fmt()),
            case("lint", taplo_lint()),
            case("sh", setup_tools()),
        ]
    };

    assert_eq!(selected(cases(), &[".mdsmith.yml"]), ["md"]);
    assert_eq!(selected(cases(), &["plan/proto.md"]), ["md"]);
    assert_eq!(selected(cases(), &[".taplo.toml"]), ["fmt", "lint"]);
    assert_eq!(
        selected(cases(), &[".taplo/schemas/cargo.json"]),
        ["fmt", "lint"]
    );
    assert_eq!(selected(cases(), &["a/b.schema.json"]), ["fmt", "lint"]);
    assert_eq!(selected(cases(), &["scripts/setup-tools.sh"]), ["sh"]);
    assert!(selected(cases(), &["crates/base/src/lib.rs"]).is_empty());
}

#[test]
fn a_check_of_an_unknown_tool_is_always_selected() {
    let cases = vec![case("new", Check::new("zizmor", &[]))];

    assert_eq!(selected(cases, &["docs/x.md"]), ["new"]);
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
    let app = "crates/app/Cargo.toml";
    let named = "[package]\nname = \"app\"\n";
    let of_app = || cargo_test("app", "t", "x");

    for (body, want) in [
        ("[dependencies]\nnope.workspace = true\n", "nope"),
        ("[dependencies]\nlib = { path = \"../lib\" }\n", "path"),
        (
            "[dependencies]\nl = { package = \"lib\", version = \"1\" }\n",
            "package",
        ),
        ("[dependencies.lib]\nworkspace = true\n", "dependencies.lib"),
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
fn every_registered_case_resolves_against_the_checkout() {
    let root = testkit::repo_root();

    let held = affected(&root, crate::cases(), &["docs/nothing.md".to_owned()]).unwrap();

    assert!(held.is_empty());
}
