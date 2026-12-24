//! The `review-bundle` executable as the review workflow runs it: two
//! trees, a diff and the stakeholder's comments in, the review bundle
//! and findings written, the review class on stdout and an exit code
//! out. Each run has a temporary `HOME` and `PARINN_HOME` and nothing
//! else of the environment but a coverage run's profile path.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use testkit::TempDir;

/// Runs the executable in `home` with `args`, after `--consent` naming
/// a file that holds no comment.
fn review_bundle(home: &Path, args: &[&Path]) -> Output {
    review_bundle_with(home, args, "[]")
}

/// Runs the executable in `home` with `args`, after `--consent` naming
/// a file that holds `comments`.
fn review_bundle_with(home: &Path, args: &[&Path], comments: &str) -> Output {
    let consent = home.join("consent.json");
    fs::write(&consent, comments).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_review-bundle"));
    command
        .env_clear()
        .env("HOME", home)
        .env("PARINN_HOME", home)
        .args(args)
        .arg("--consent")
        .arg(&consent);
    // Coverage of the executable needs its profile path, the one
    // variable the run keeps.
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }

    command.output().unwrap()
}

/// The flags for `base`, `head`, `diff` and `out`.
fn flags<'a>(base: &'a Path, head: &'a Path, diff: &'a Path, out: &'a Path) -> Vec<&'a Path> {
    vec![
        Path::new("--base"),
        base,
        Path::new("--head"),
        head,
        Path::new("--diff"),
        diff,
        Path::new("--out"),
        out,
    ]
}

#[test]
fn the_executable_bundles_this_repository_against_itself() {
    let out = TempDir::new().unwrap();
    let diff = out.path().join("pr.diff");
    fs::write(
        &diff,
        "diff --git a/docs/agents/review-code.md b/docs/agents/review-code.md\n+ENG-28\n",
    )
    .unwrap();
    let root = testkit::repo_root();

    let run = review_bundle(out.path(), &flags(&root, &root, &diff, out.path()));

    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let stdout = String::from_utf8(run.stdout).unwrap();
    assert!(stdout.contains("class=deep"), "{stdout}");
    assert!(out.path().join("bundle.md").is_file());
    assert!(out.path().join("checked.json").is_file());
}

#[test]
fn the_executable_blocks_a_stakeholder_path_without_a_consent() {
    let out = TempDir::new().unwrap();
    let diff = out.path().join("pr.diff");
    fs::write(
        &diff,
        "diff --git a/docs/agents/review-code.md b/docs/agents/review-code.md\n+ENG-28\n",
    )
    .unwrap();
    let root = testkit::repo_root();

    let run = review_bundle(out.path(), &flags(&root, &root, &diff, out.path()));

    assert_eq!(run.status.code(), Some(0));
    let checked: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.path().join("checked.json")).unwrap())
            .unwrap();
    let blocked =
        checked.as_array().unwrap().iter().any(|f| {
            f["severity"] == "blocking" && f["body"].as_str().unwrap().contains("(ENG-21)")
        });
    assert!(
        blocked,
        "no ENG-21 finding for a stakeholder path: {checked}"
    );
}

/// The diff the consent tests read: a shared section of the agent
/// instructions, and the size list changed by `lines`.
fn consent_diff(lines: &str) -> String {
    format!(
        "diff --git a/docs/agents/review-code.md b/docs/agents/review-code.md\n+ENG-28\n\
         diff --git a/{0} b/{0}\n{lines}",
        review_bundle::size_list::SIZE_LIST
    )
}

/// The severities of the findings that cite `id` when the diff is
/// `diff` and the stakeholder consented to `consented`'s diffs.
fn severities(diff: &str, consented: &str, id: &str) -> Vec<String> {
    let out = TempDir::new().unwrap();
    let file = out.path().join("pr.diff");
    fs::write(&file, diff).unwrap();
    let root = testkit::repo_root();
    let files = review_bundle::consent::digests(consented);
    let comments = serde_json::json!([{"author": "owner", "at": "t", "files": files}]);

    let run = review_bundle_with(
        out.path(),
        &flags(&root, &root, &file, out.path()),
        &comments.to_string(),
    );

    assert_eq!(run.status.code(), Some(0));
    let read = |name: &str| -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(out.path().join(name)).unwrap()).unwrap()
    };
    // What a later /consent names: the diffs as they are.
    let consentable = read("consent.json");
    assert_eq!(
        consentable["docs/agents/review-code.md"],
        review_bundle::consent::digests(diff)["docs/agents/review-code.md"]
    );
    read("checked.json")
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["body"].as_str().unwrap().contains(id))
        .map(|f| f["severity"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_executable_takes_consent_only_for_the_diffs_it_names() {
    let diff = consent_diff("");
    let edited = diff.replace("+ENG-28", "+ENG-29");

    assert_eq!(severities(&diff, &diff, "(ENG-21)"), ["nit"]);
    assert_eq!(severities(&edited, &diff, "(ENG-21)"), ["blocking"]);
}

#[test]
fn the_executable_blocks_a_lengthened_size_list_until_consented() {
    let raised = consent_diff("-crates/a/src/lib.rs 1100\n+crates/a/src/lib.rs 1101\n");
    let lowered = consent_diff("-crates/a/src/lib.rs 1100\n+crates/a/src/lib.rs 1099\n");

    assert_eq!(severities(&raised, "", "(ENG-34)"), ["blocking"]);
    assert_eq!(severities(&raised, &raised, "(ENG-34)"), ["nit"]);
    assert!(severities(&lowered, "", "(ENG-34)").is_empty());
}

#[test]
fn the_executable_exits_2_on_a_wrong_command_line() {
    let home = TempDir::new().unwrap();

    let run = review_bundle(home.path(), &[Path::new("--nope")]);

    assert_eq!(run.status.code(), Some(2));
    assert!(!run.stderr.is_empty());
}

#[test]
fn the_executable_exits_1_on_a_tree_it_cannot_read() {
    let home = TempDir::new().unwrap();
    let diff = home.path().join("pr.diff");
    fs::write(&diff, "").unwrap();
    let missing = home.path().join("no-such-tree");

    let run = review_bundle(
        home.path(),
        &flags(&missing, &testkit::repo_root(), &diff, home.path()),
    );

    assert_eq!(run.status.code(), Some(1));
    assert!(run.stdout.is_empty());
    assert!(!run.stderr.is_empty());
}

/// Copies the file or directory `rel` from `from` to `to`.
fn copy(from: &Path, to: &Path, rel: &str) {
    let (src, dst) = (from.join(rel), to.join(rel));
    if src.is_file() {
        fs::create_dir_all(dst.parent().unwrap()).unwrap();
        fs::copy(&src, &dst).unwrap();
        return;
    }
    for entry in fs::read_dir(&src).unwrap() {
        let name = entry.unwrap().file_name();
        copy(from, to, &format!("{rel}/{}", name.to_string_lossy()));
    }
}

#[test]
fn the_executable_refuses_a_live_scenario_put_back_on_pending() {
    let root = testkit::repo_root();
    let home = TempDir::new().unwrap();
    let head = home.path().join("head");
    for rel in ["docs/srs", "features", "docs/adr", ".github/CODEOWNERS"] {
        copy(&root, &head, rel);
    }
    let feature = head.join("features/engineering.feature");
    let body = fs::read_to_string(&feature).unwrap();
    assert!(body.contains("  @ENG-28 @P0\n"), "ENG-28 is no longer live");
    fs::write(
        &feature,
        body.replace("  @ENG-28 @P0\n", "  @ENG-28 @P0 @pending\n"),
    )
    .unwrap();
    let diff = home.path().join("pr.diff");
    fs::write(
        &diff,
        "diff --git a/features/engineering.feature b/features/engineering.feature\n",
    )
    .unwrap();

    let run = review_bundle(home.path(), &flags(&root, &head, &diff, home.path()));

    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let checked: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(home.path().join("checked.json")).unwrap())
            .unwrap();
    // The scenario's finding alone: `features/` has no code owner, so
    // ENG-21 asks nothing and the ratchet is what blocks.
    assert!(
        !checked
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["body"].as_str().unwrap().contains("(ENG-21)")),
        "{checked}"
    );
    let scenario = checked
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["body"].as_str().unwrap().contains("ENG-28"))
        .expect("a finding on ENG-28");
    assert_eq!(scenario["severity"], "blocking", "{checked}");
}
