//! `parinn result-receipt plan`, `make` and `check` end to end, the
//! built core confined to its boundary (ENG-12) in an isolated home: a
//! plan names the checks, a receipt signed by the node's device key is
//! accepted by a check that lists that key and this executable, every
//! check is a gap in the first cut (its results are claims, ENG-42),
//! and a receipt with one changed byte is refused (ENG-44).

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]
#![allow(
    clippy::panic,
    reason = "a start the confinement refuses fails the test with its message"
)]

use std::fs;
use std::path::Path;
use std::process::Output;

use serde_json::Value;
use testkit::boundary::{Component, Confinement};

const COMMIT: &str = "1111111111111111111111111111111111111111";
const TREE: &str = "2222222222222222222222222222222222222222";

/// Runs the core with `args` in `home`, confined; the exit code and the
/// output, whatever the code.
#[track_caller]
fn parinn(home: &Path, args: &[&str]) -> Output {
    let identity = home.join("machine-id").display().to_string();
    Confinement::of(Component::Core)
        .unwrap_or_else(|e| panic!("{e}"))
        .run_in(
            Path::new(env!("CARGO_BIN_EXE_parinn")),
            args,
            home,
            &[("PARINN_TEST_NODE_IDENTITY", &identity)],
            None,
        )
        .unwrap_or_else(|e| panic!("{e}"))
}

fn text(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn write(dir: &Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path.display().to_string()
}

/// Starts the node, which mints its device key, by ingesting one run.
#[track_caller]
fn start_node(home: &Path) {
    let dir = home.join(".claude/projects/p");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.jsonl");
    fs::write(&path, "a\n").unwrap();
    let out = parinn(home, &["ingest", "--path", path.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// `plan` names both checks, and starts none.
#[track_caller]
fn assert_plan_names_two_checks(home: &Path, checks: &str) {
    let plan = parinn(
        home,
        &[
            "result-receipt",
            "plan",
            "--checks",
            checks,
            "--script",
            "check.sh",
            "--run",
            "gate.sh",
        ],
    );
    assert!(plan.status.success());
    let plan: Value = serde_json::from_str(&text(&plan)).unwrap();
    assert_eq!(plan["checks"].as_array().unwrap().len(), 2);
}

/// A check that refused the receipt, exit 1, and said why.
#[track_caller]
fn assert_refused_for_its_signature(refused: &Output) {
    assert_eq!(refused.status.code(), Some(1));
    let report: Value = serde_json::from_str(&text(refused)).unwrap();
    assert_eq!(report["accepted"], false);
    assert!(
        report["refusals"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("signature does not verify")
    );
}

#[test]
fn plan_make_and_check_run_end_to_end() {
    let home = testkit::TempDir::new().unwrap();
    let home = home.path();
    start_node(home);
    let work = home.join("work");
    fs::create_dir_all(&work).unwrap();
    let checks = write(
        &work,
        "checks.txt",
        "# gates\nfmt|fast|cargo fmt\nlint|fast|cargo clippy\n",
    );

    assert_plan_names_two_checks(home, &checks);

    let results = write(&work, "results.txt", "fmt 0\nlint 0\n");
    let made = parinn(
        home,
        &[
            "result-receipt",
            "make",
            "--checks",
            &checks,
            "--commit",
            COMMIT,
            "--tree",
            TREE,
            "--results",
            &results,
        ],
    );
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    let receipt: Value = serde_json::from_str(&text(&made)).unwrap();
    let receipt_file = write(&work, "receipt.json", &text(&made));
    let key = receipt["public_key"].as_str().unwrap();
    let executable = receipt["body"]["executable"].as_str().unwrap();
    let keys = write(&work, "keys.txt", &format!("# the node\n{key}\n"));
    let exes = write(&work, "exes.txt", &format!("{executable}\n"));
    let check = |file: &str| {
        parinn(
            home,
            &[
                "result-receipt",
                "check",
                file,
                "--checks",
                &checks,
                "--keys",
                &keys,
                "--executables",
                &exes,
                "--commit",
                COMMIT,
                "--tree",
                TREE,
            ],
        )
    };

    let accepted = check(&receipt_file);

    assert_eq!(accepted.status.code(), Some(0));
    let report: Value = serde_json::from_str(&text(&accepted)).unwrap();
    assert_eq!(report["accepted"], true);
    assert_eq!(report["gaps"].as_array().unwrap().len(), 3);
    assert_eq!(report["gaps"][2]["name"], "review");
    assert_eq!(report["answered"].as_array().unwrap().len(), 0);

    let tampered = write(
        &work,
        "tampered.json",
        &text(&made).replace("\"exit_status\":0", "\"exit_status\":1"),
    );
    assert_refused_for_its_signature(&check(&tampered));

    let usage = parinn(home, &["result-receipt", "check"]);
    assert_eq!(usage.status.code(), Some(2));
}
