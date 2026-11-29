//! `parinn result-receipt plan`, `make` and `check` end to end, the
//! built core confined to its boundary (ENG-12) in an isolated home. A
//! plan names each check's planned command; the editing run's transcript,
//! of Claude Code 2.1.296's recorded shape, holds two planned Bash calls,
//! one passing and one with `is_error` true, and a third bound to another
//! entry; `make` signs both results with their addresses, each `claim`
//! while its tree is unbound (ENG-42); `check` finds every check a gap,
//! and refuses a receipt with one changed byte (ENG-44). Each gap and
//! refusal is in the home's audit log under its counter (I6).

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

use serde_json::{Value, json};
use testkit::boundary::{Component, Confinement};

const COMMIT: &str = "1111111111111111111111111111111111111111";
const TREE: &str = "2222222222222222222222222222222222222222";
const SCRIPT: &str = "templates/result-receipt/check.sh";
const PROGRAM: &str = "scripts/ci-gate.sh";
const LIST: &str = "# gates\nfmt|fast|cargo fmt\nlint|fast|cargo clippy\ntest|fast|cargo test\ndoc|fast|cargo doc\n";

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

fn text_of(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn write(dir: &Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    path.display().to_string()
}

/// Ingests the editing run `t`, whose transcript holds `lines`, which
/// starts the node and mints its device key; the writer it went to.
#[track_caller]
fn ingest(home: &Path, lines: &[Value]) -> String {
    let dir = home.join(".claude/projects/p");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.jsonl");
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(&path, text).unwrap();
    let out = parinn(home, &["ingest", "--path", path.to_str().unwrap()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let said = text_of(&out);

    said.split("into writer ").nth(1).unwrap().trim().to_owned()
}

/// A recorded Bash call of `command` and its result, numbered `n`.
fn bash(n: u64, command: &str, is_error: bool) -> Vec<Value> {
    let mut pair = testkit::transcript::pair(n, "output").unwrap();
    pair[0]["message"]["content"][0]["input"]["command"] = json!(command);
    pair[1]["message"]["content"][0]["is_error"] = json!(is_error);
    pair
}

/// `plan` names each check of `checks` with its planned command, and
/// starts none: the commands, in the list's order, and the entry digests.
#[track_caller]
fn plan(home: &Path, checks: &str) -> Vec<(String, String)> {
    let plan = parinn(
        home,
        &[
            "result-receipt",
            "plan",
            "--checks",
            checks,
            "--script",
            SCRIPT,
            "--program",
            PROGRAM,
        ],
    );
    assert!(plan.status.success());
    let plan: Value = serde_json::from_str(&text_of(&plan)).unwrap();

    plan["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let command = c["command"].as_str().unwrap().to_owned();
            (command, c["entry_digest"].as_str().unwrap().to_owned())
        })
        .collect()
}

/// A check that refused the receipt, exit 1, and said why.
#[track_caller]
fn assert_refused_for_its_signature(refused: &Output) {
    assert_eq!(refused.status.code(), Some(1));
    let report: Value = serde_json::from_str(&text_of(refused)).unwrap();
    assert_eq!(report["accepted"], false);
    assert!(
        report["refusals"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("signature does not verify")
    );
}

/// The `make` arguments for `checks` and run `t`.
fn make_args(checks: &str) -> Vec<&str> {
    vec![
        "result-receipt",
        "make",
        "--checks",
        checks,
        "--commit",
        COMMIT,
        "--tree",
        TREE,
        "--script",
        SCRIPT,
        "--program",
        PROGRAM,
        "--run",
        "t",
    ]
}

/// The receipt holds fmt's and lint's results, in `writer`, each a
/// fresh `claim` on an unbound tree, lint's failed.
#[track_caller]
fn assert_two_unbound_claims(receipt: &Value, writer: &str) {
    let results = receipt["body"]["results"].as_array().unwrap();
    let names: Vec<&str> = results
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["fmt", "lint"]);
    for (result, passed) in results.iter().zip([true, false]) {
        assert_eq!(result["passed"], passed);
        assert_eq!(result["evidence_class"], "claim");
        assert_eq!(result["tree"], "unbound");
        assert_eq!(result["origin"], "fresh");
        let address = result["address"].as_str().unwrap();
        assert!(address.starts_with(&format!("{writer}:")), "{address}");
    }
    assert_ne!(results[0]["address"], results[1]["address"]);
}

/// The details of the entries of `home`'s audit log that `counter`
/// counts.
fn counted(home: &Path, counter: &str) -> Vec<String> {
    audit::log::Log::new(home.join(".parinn/audit"))
        .entries()
        .unwrap()
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some(counter))
        .map(|e| e.detail)
        .collect()
}

/// The report of an accepted receipt: every check and the review a gap.
#[track_caller]
fn assert_every_check_a_gap(accepted: &Output) {
    assert_eq!(accepted.status.code(), Some(0));
    let report: Value = serde_json::from_str(&text_of(accepted)).unwrap();
    assert_eq!(report["accepted"], true);
    assert_eq!(report["answered"].as_array().unwrap().len(), 0);
    let gaps: Vec<(&str, &str)> = report["gaps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (g["name"].as_str().unwrap(), g["reason"].as_str().unwrap()))
        .collect();
    assert_eq!(gaps.len(), 5);
    assert_eq!(
        gaps[0],
        ("fmt", "its evidence class claim is below own check")
    );
    assert_eq!(gaps[1], ("lint", "its result failed"));
    assert_eq!(gaps[2], ("test", "the receipt holds no result for it"));
    assert_eq!(gaps[3], ("doc", "the receipt holds no result for it"));
    assert_eq!(gaps[4].0, "review");
}

#[test]
fn plan_make_and_check_run_end_to_end() {
    let home = testkit::TempDir::new().unwrap();
    let home = home.path();
    let work = home.join("work");
    fs::create_dir_all(&work).unwrap();
    let checks = write(&work, "checks.txt", LIST);
    let planned = plan(home, &checks);
    assert_eq!(planned.len(), 4);
    // The run ran test's command bound to fmt's entry, and never doc's.
    let other_entry = planned[2].0.replace(&planned[2].1, &planned[0].1);
    let writer = ingest(
        home,
        &[
            bash(1, &planned[0].0, false),
            bash(2, &planned[1].0, true),
            bash(3, &other_entry, false),
        ]
        .concat(),
    );

    let made = parinn(home, &make_args(&checks));
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );
    let receipt: Value = serde_json::from_str(&text_of(&made)).unwrap();
    assert_two_unbound_claims(&receipt, &writer);
    let receipt_file = write(&work, "receipt.json", &text_of(&made));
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

    assert_every_check_a_gap(&check(&receipt_file));
    assert_eq!(
        counted(home, "result_receipt_gap"),
        [
            "a gap, a claim, for check fmt",
            "a gap, a failed result, for check lint",
            "a gap, no result, for check test",
            "a gap, no result, for check doc",
            "a gap, the author's own word, for review",
        ]
    );

    let tampered = write(
        &work,
        "tampered.json",
        &text_of(&made).replacen("\"passed\":false", "\"passed\":true", 1),
    );
    assert_refused_for_its_signature(&check(&tampered));
    assert_eq!(
        counted(home, "result_receipt_refused"),
        ["the signature does not verify under the result receipt's domain tag"]
    );
    let gaps = counted(home, "result_receipt_gap");
    assert_eq!(gaps.len(), 10);
    assert_eq!(gaps[5], "a gap, the receipt refused, for check fmt");

    let usage = parinn(home, &["result-receipt", "check"]);
    assert_eq!(usage.status.code(), Some(2));
}
