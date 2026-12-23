//! What each case's check reads, as data: a list of repository paths.
//! An entry is a path, a directory ending in `/`, or `*` and the end of
//! a name. The lists were taken from the files each check opened, and
//! hold more where in doubt: a path too many only injects a case that
//! could have been left out. A check the tables do not know reads
//! everything.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use super::manifests::Workspace;
use super::{CORE, SCENARIOS, SelectError, scenario_tag, tags};
use crate::{Case, Check};

/// A list of everything, for a check the tables do not know.
pub(super) const EVERYTHING: &str = "*";

/// The workspace's crates and tooling.
const SOURCES: &[&str] = &["crates/", "tooling/"];
/// The records the review is bundled from.
const SPEC: &[&str] = &["docs/adr/", "docs/srs/", "features/"];
/// CI's workflows and the scripts they run.
const CI: &[&str] = &[".github/workflows/", "scripts/"];
/// The review's agents, its runs and the workflows that start them.
const REVIEW: &[&str] = &[".claude/", ".github/workflows/", "scripts/"];
/// The review's agents and the records it is bundled from.
const BUNDLE: &[&str] = &[
    ".claude/",
    ".github/",
    "docs/adr/",
    "docs/agents/",
    "docs/review-evaluation.md",
    "docs/srs/",
    "features/",
    "scripts/",
];
/// The reviewer components and their evaluation cases.
const COMPONENTS: &[&str] = &[
    ".claude/",
    ".frit.yml",
    ".github/",
    ".taplo/",
    "AGENTS.md",
    "CLAUDE.md",
    "README.md",
    "codecov.yml",
    "crates/",
    "docs/",
    "features/",
    "scripts/",
    "tooling/",
];

/// The paths a package's tests read beyond the crates they are built
/// from: package, test target, the start of the test's name, paths.
/// The first that fits counts.
#[rustfmt::skip]
const TESTS: &[(&str, &str, &str, &[&[&str]])] = &[
    ("adr", "records", "", &[&["docs/adr/"]]),
    ("benchmark", "accepted_file", "", &[]),
    ("engineering", "lib", "review_consent", &[BUNDLE]),
    ("engineering", "lib", "review_runs", &[BUNDLE]),
    ("engineering", "lib", "review_evaluation", &[]),
    ("engineering", "lib", "review_workflow", &[CI]),
    ("engineering", "lib", "review_", &[REVIEW]),
    ("engineering", "lib", "stability_measurement", &[CI]),
    ("engineering", "benchmark_gate", "benchmarks_and", &[SOURCES, &[".github/", "scripts/"]]),
    ("engineering", "benchmark_gate", "ci_gates", &[CI]),
    ("engineering", "benchmark_gate", "the_benchmark_suite", &[&["docs/srs/"]]),
    ("engineering", "benchmark_gate", "the_calibration", &[&["tooling/calibrate/"]]),
    ("engineering", "boundary", "every_privacy", &[SOURCES, &["*.md", "docs/", "features/"]]),
    ("engineering", "boundary", "no_telemetry", &[SOURCES, &["*Cargo.toml", "Cargo.lock", "docs/srs/", "fuzz/"]]),
    ("engineering", "boundary", "only_the_core", &[SOURCES, &["docs/srs/"]]),
    ("engineering", "boundary", "the_action_gives", &[&["actions/"]]),
    ("engineering", "boundary", "the_boundary", &[SOURCES, CI, &["docs/srs/"]]),
    ("engineering", "boundary", "the_core_opens", &[SOURCES, CI]),
    ("engineering", "boundary", "the_threat", &[SOURCES, &["docs/security/", "docs/srs/", "features/"]]),
    ("engineering", "checkout", "no_product", &[SOURCES]),
    ("engineering", "checkout", "the_changelog", &[&["CHANGELOG.md", "docs/changelog/"]]),
    ("engineering", "checkout", "the_checkout_s_codeowners", &[SOURCES, &[
        ".claude/", ".github/", ".mdsmith.yml", "*.rs", "AGENTS.md", "CLAUDE.md", "codecov.yml",
        "deny.toml", "docs/", "fuzz/", "mise.dev.lock", "mise.dev.toml", "scripts/",
    ]]),
    ("engineering", "checkout", "the_checkout_s_languages", &[&[".gitignore", "fuzz/"]]),
    ("engineering", "checkout", "the_checkout_s_nightly", &[&[".github/"]]),
    ("engineering", "checkout", "the_checkout_s_release", &[CI]),
    ("engineering", "checkout", "the_checkout_s_review_agents", &[&[".claude/", "docs/domain-model/", "docs/srs/"]]),
    ("engineering", "checkout", "the_checkout_s_reviewer", &[COMPONENTS]),
    ("engineering", "checkout", "the_checkout_s_rule", &[&[".github/"]]),
    ("engineering", "checkout", "the_product", &[SOURCES]),
    ("engineering", "checkout", "the_workspace", &[SOURCES]),
    ("engineering", "confinement", "", &[SOURCES]),
    ("engineering", "ids", "", &[&["*.md", "tooling/engineering/"]]),
    ("engineering", "isolation", "only_the", &[SOURCES]),
    ("engineering", "isolation", "the_agent", &[&[".claude/", "*AGENTS.md", "*CLAUDE.md"]]),
    ("engineering", "isolation", "the_ci", &[CI]),
    ("engineering", "static_analysis", "", &[SOURCES, CI, &["*Cargo.toml", "*clippy.toml"]]),
    ("finding-ledger", "carried", "", &[&["docs/domain-model/", "docs/srs/", "features/", "plan/"]]),
    ("harness-contract", "contract", "", &[&["testdata/"]]),
    ("parinn", "clippy", "", &[]),
    ("parinn", "lib", "", &[]),
    ("parinn", "e2e_parinn", "", &[]),
    ("parinn", "reach", "", &[SOURCES]),
    ("review-bundle", "lib", "", &[]),
    ("review-bundle", "bundle", "", &[BUNDLE]),
    ("review-bundle", "e2e_review_bundle", "", &[BUNDLE]),
    ("review-eval", "", "", &[]),
    ("review-gate", "", "", &[]),
    ("review-report", "", "", &[]),
    ("review-run", "", "", &[]),
    ("scenario", "gate", "every_step", &[&["features/", "tooling/scenario/"]]),
    ("scenario", "gate", "specification", &[&["docs/srs/", "features/"]]),
    ("srs", "gates", "", &[&[".claude/", "docs/srs/", "features/"]]),
    ("store", "sqlite_build", "", &[]),
    ("testkit", "lib", "", &[]),
];

/// The paths a scenario's steps read beyond its crates and the features
/// files that hold its tag.
#[rustfmt::skip]
const SCENARIO_STEPS: &[(&str, &[&[&str]])] = &[
    ("@ASM-05", &[&["testdata/"]]),
    ("@ASM-09", &[&["docs/srs/", "testdata/"]]),
    ("@ENG-01", &[CI]),
    ("@ENG-02", &[SOURCES]),
    ("@ENG-07", &[CI, &["fuzz/"]]),
    ("@ENG-09", &[SOURCES]),
    ("@ENG-11", &[SOURCES, CI, &["docs/srs/"]]),
    ("@ENG-14", &[SOURCES, &["*.md", ".claude/", "features/"]]),
    ("@ENG-18", &[SOURCES, SPEC, &["DEPENDENCIES.md", "deny.toml", "fuzz/"]]),
    ("@ENG-20", &[CI]),
    ("@ENG-24", &[&["SECURITY.md"]]),
    ("@ENG-26", &[&["docs/adr/"]]),
    ("@ENG-27", &[SOURCES, CI, &[
        ".claude/", ".github/", "CLAUDE.md", "SECURITY.md", "actions/", "deny.toml", "docs/",
        "features/", "fuzz/", "licenses/", "testdata/",
    ]]),
    ("@ENG-28", &[BUNDLE, &[".gitignore", "fuzz/"]]),
    ("@ENG-30", &[SOURCES, CI, &["deny.toml", "licenses/"]]),
    ("@ENG-31", &[SOURCES, CI, &["deny.toml", "licenses/"]]),
    ("@ENG-32", &[COMPONENTS]),
    ("@ENG-33", &[&[".github/", "scripts/"]]),
    ("@ENG-34", &[SOURCES, CI, &[
        "*.feature", "*.rs", "*.sh", "*.toml", "*.yaml", "*.yml", "docs/srs/", "features/",
    ]]),
    ("@ENG-39", &[REVIEW]),
    ("@RCL-01", &[&["testdata/"]]),
];

/// The paths each other tool reads.
#[rustfmt::skip]
const TOOLS: &[(&str, &[&str])] = &[
    // Markdown, and what a directive includes or a link names.
    ("mdsmith", &["*.md", ".mdsmith.yml", "plan/", "research/"]),
    ("taplo", &["*.toml", "*.schema.json", ".taplo/"]),
    ("sh", &["mise.dev.toml", "scripts/"]),
];

/// Whether `entry` of a read list holds `path`.
#[must_use]
pub fn entry_matches(entry: &str, path: &str) -> bool {
    match entry.strip_prefix('*') {
        Some(end) => path.ends_with(end),
        None if entry.ends_with('/') => path.starts_with(entry),
        None => path == entry,
    }
}

/// The checkout the read lists are taken against.
pub struct Tree {
    workspace: Workspace,
    /// The features files that hold each tag.
    tagged: BTreeMap<String, BTreeSet<String>>,
    /// The changed features files that no longer exist, which may have
    /// held any tag.
    gone: Vec<String>,
}

impl Tree {
    /// Reads the checkout at `root`, where `changed` paths changed.
    ///
    /// # Errors
    ///
    /// Fails when a manifest or a features file cannot be read or
    /// resolved.
    pub fn read(root: &Path, changed: &[String]) -> Result<Self, SelectError> {
        let (mut tagged, mut gone) = (BTreeMap::<String, BTreeSet<String>>::new(), Vec::new());
        for path in features(root)?.iter().chain(changed) {
            if !path.starts_with("features/") {
                continue;
            }
            match fs::read_to_string(root.join(path)) {
                Ok(body) => {
                    for tag in tags(&body) {
                        tagged.entry(tag).or_default().insert(path.clone());
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => gone.push(path.clone()),
                Err(source) => {
                    let file = path.clone();
                    return Err(SelectError::Io { file, source });
                }
            }
        }
        Ok(Self {
            workspace: Workspace::read(root)?,
            tagged,
            gone,
        })
    }

    /// The paths `case` reads: the file it injects and what its check
    /// reads.
    ///
    /// # Errors
    ///
    /// Fails when the package a check names cannot be resolved.
    pub fn reads(&self, case: &Case) -> Result<Vec<String>, SelectError> {
        let mut list = vec![
            case.injection.file.to_owned(),
            case.injection.edited().to_owned(),
        ];
        let check = &case.check;
        if check.tool == "cargo" {
            list.extend(self.cargo(check)?);
        } else {
            let paths = TOOLS.iter().find(|(tool, _)| *tool == check.tool);
            let everything: &[&str] = &[EVERYTHING];
            list.extend(owned(paths.map_or(everything, |(_, paths)| paths)));
        }
        Ok(list)
    }

    /// What a cargo check reads: the crates it is built from, and what
    /// its tests or steps read.
    fn cargo(&self, check: &Check) -> Result<Vec<String>, SelectError> {
        let package = after(check, "-p")
            .ok_or_else(|| SelectError::Unresolved(format!("{check} names no package")))?;
        let mut list = self.workspace.dirs(package)?;
        if package == SCENARIOS {
            list.extend(self.workspace.dirs(CORE)?);
        }
        // What those crates include from outside their directories.
        for (dir, included) in [
            ("crates/parinn/", "licenses/"),
            ("crates/envelope/", "testdata/"),
        ] {
            if list.iter().any(|d| d == dir) {
                list.push(included.to_owned());
            }
        }
        let paths = match scenario_tag(check) {
            Some(tag) => {
                list.extend(self.tagged.get(tag).into_iter().flatten().cloned());
                list.extend(self.gone.iter().cloned());
                SCENARIO_STEPS.iter().find(|(t, _)| *t == tag).map(|s| s.1)
            }
            None => tests_read(check, package),
        };
        match paths {
            Some(groups) => list.extend(groups.iter().flat_map(|g| owned(g))),
            None => list.push(EVERYTHING.to_owned()),
        }
        Ok(list)
    }
}

/// The entry of [`TESTS`] for `check` of `package`.
fn tests_read(check: &Check, package: &str) -> Option<&'static [&'static [&'static str]]> {
    let target = match check.args.first().map(String::as_str) {
        Some("clippy") => "clippy",
        _ if check.args.iter().any(|a| a == "--lib") => "lib",
        _ => after(check, "--test").map_or("", String::as_str),
    };
    let name = after(check, "--exact").map_or("", String::as_str);
    TESTS
        .iter()
        .find(|(p, t, start, _)| {
            *p == package && (t.is_empty() || *t == target) && name.starts_with(start)
        })
        .map(|entry| entry.3)
}

/// The argument of `check` after `flag`.
fn after<'a>(check: &'a Check, flag: &str) -> Option<&'a String> {
    check.args.iter().skip_while(|a| *a != flag).nth(1)
}

fn owned(paths: &[&str]) -> impl Iterator<Item = String> {
    paths.iter().map(|p| (*p).to_owned())
}

/// The features files of the checkout.
fn features(root: &Path) -> Result<Vec<String>, SelectError> {
    let io = |source| SelectError::Io {
        file: "features".to_owned(),
        source,
    };
    let entries = match fs::read_dir(root.join("features")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io(e)),
    };
    entries
        .map(|e| {
            let name = e.map_err(io)?.file_name();
            Ok(format!("features/{}", name.to_string_lossy()))
        })
        .filter(|f| f.as_ref().map_or(true, |f| f.ends_with(".feature")))
        .collect()
}
