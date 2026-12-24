use std::path::PathBuf;

use serde_json::json;
use testkit::TempDir;

use super::super::rule_beside;
use super::*;

/// The checkout's script.
fn script() -> String {
    fs::read_to_string(testkit::repo_root().join(SCRIPT)).unwrap()
}

/// What an earlier review of [`HEAD`] kept, its one finding blocking, in
/// a directory under `dir`, and the file of the rulings on it.
fn kept(dir: &Path) -> (PathBuf, String) {
    let handle = "0a1b2c3d4e5f6071";
    let raised = json!({
        "outcome": {"verdict": "request_changes", "summary": "s"},
        "rulable": [{
            "handle": handle,
            "finding": {"path": "a.rs", "line": 3, "severity": "blocking", "body": "x"},
        }],
    });
    let kept = dir.join("kept");
    fs::create_dir_all(kept.join("reports")).unwrap();
    for (name, body) in [
        ("raised.json", raised),
        (
            "run-id.json",
            json!({"head": HEAD, "inputs": "i", "split": 1, "agents": {}}),
        ),
        ("gaps.json", json!([])),
        ("dispatch.json", json!({"review-code": []})),
        ("consulted.json", json!(["review-code"])),
        ("answers.json", json!({})),
    ] {
        fs::write(kept.join(name), body.to_string()).unwrap();
    }

    (kept, rule_beside(dir, &[handle.to_owned()]).unwrap())
}

/// What the check says of a checkout whose script is `script`.
fn checked(script: &str) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    fs::create_dir(dir.path().join("scripts")).unwrap();
    fs::write(dir.path().join(SCRIPT), script).unwrap();
    let (kept, rulings) = kept(dir.path());
    let checkout = Checkout::new(dir.path());

    reuse_problems(&checkout, &dir.path().join("work"), &kept, (&rulings, 1)).unwrap()
}

#[test]
fn the_checkout_s_script_applies_the_rulings_to_what_an_earlier_review_kept() {
    assert_eq!(checked(&script()), Vec::<String>::new());
}

#[test]
fn a_script_that_reuses_a_review_outcome_without_the_rulings_is_named() {
    let given = " --rulings \"$RUNNER_TEMP/rulings.json\")";
    for (from, to, why) in [
        (
            " \"$settled\" > review/run.txt".to_owned(),
            " > review/run.txt",
            "does not say in the job summary how many",
        ),
        (
            format!("review/dispatch.json \\\n   {given}"),
            "review/dispatch.json)",
            "does not apply the stakeholder's rulings to it: The verdict run 7 kept could not be weighed",
        ),
        (
            format!("--dir review{given}"),
            "--dir review)",
            "does not apply the stakeholder's rulings to it: The stakeholder's rulings could not be applied",
        ),
        (
            "\"$kept/raised.json\" \"$kept/consulted.json\"".to_owned(),
            "\"$kept/consulted.json\"",
            "does not apply the stakeholder's rulings to it: The stakeholder's rulings could not be applied",
        ),
        (
            "decided false \"The stakeholder's rulings".to_owned(),
            "echo \"The stakeholder's rulings",
            "cannot be applied to is reused all the same",
        ),
    ] {
        let script = script();
        let drifted = script.replace(&from, to);
        assert_ne!(drifted, script, "{from}");

        let got = checked(&drifted);

        assert_eq!(got.len(), 1, "{from}: {got:?}");
        assert!(got[0].contains(why), "{from}: {got:?}");
    }
}

#[test]
fn a_kept_review_that_cannot_be_weighed_or_settled_is_an_error_saying_why() {
    let dir = TempDir::new().unwrap();
    let (kept, rulings) = kept(dir.path());
    fs::remove_file(kept.join("raised.json")).unwrap();

    let err = lay_out(&dir.path().join("work"), &kept, &rulings).unwrap_err();

    assert!(err.starts_with("review-run previous: read "), "{err}");
    assert!(err.contains("raised.json"), "{err}");
}

#[test]
fn a_checkout_without_the_script_is_an_error_naming_it() {
    let dir = TempDir::new().unwrap();
    let (kept, rulings) = kept(dir.path());
    let checkout = Checkout::new(dir.path());

    let got = reuse_problems(&checkout, &dir.path().join("work"), &kept, (&rulings, 1));

    let err = got.unwrap_err();
    assert!(err.starts_with(&format!("{SCRIPT} failed: ")), "{err}");
}
