use std::fs;

use testkit::TempDir;

use super::*;

fn call(args: &[&str]) -> (u8, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(args.iter().map(|a| (*a).to_owned()), &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

/// A review's work directory with `verdict`, under `root`.
fn review(root: &TempDir, name: &str, verdict: &str, head: &str) -> String {
    let dir = root.path().join(name);
    fs::create_dir_all(dir.join("review")).unwrap();
    fs::write(
        dir.join("review/outcome.json"),
        format!(r#"{{"verdict":"{verdict}","findings":[]}}"#),
    )
    .unwrap();
    fs::write(
        dir.join("review/run-id.json"),
        format!(r#"{{"head":"{head}","inputs":"i"}}"#),
    )
    .unwrap();
    dir.display().to_string()
}

#[test]
fn a_wrong_command_line_prints_the_usage() {
    for args in [
        &[][..],
        &["other"],
        &["review"],
        &["write"],
        &["write", "--out", "x"],
        &["stability", "--out", "x", "one"],
        &["stability", "--in", "x", "one", "two"],
        &["stability"],
        &["snapshots"],
        &["snapshots", "a", "b"],
        &["snapshots", "a", "--only"],
        &["snapshots", "a", "--only", "x", "--only", "y"],
        &["snapshots", "a", "--tree", "x"],
    ] {
        let (code, _, err) = call(args);
        assert_eq!(code, EXIT_USAGE, "{args:?}");
        assert!(err.contains(USAGE), "{args:?}");
    }
}

#[test]
fn write_writes_the_run_list_and_the_report_of_a_work_directory() {
    let root = TempDir::new().unwrap();
    let dir = review(&root, "w", "approve", "abc");

    let (code, _, err) = call(&["write", "--workdir", &dir]);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(
        fs::read_to_string(format!("{dir}/{}", crate::AGENT_RUNS))
            .unwrap()
            .starts_with("{\"review\":")
    );
    assert!(
        fs::read_to_string(format!("{dir}/{}", crate::REPORT))
            .unwrap()
            .contains("approve")
    );
}

#[test]
fn write_names_each_file_it_could_not_write_and_fails() {
    let root = TempDir::new().unwrap();
    let dir = review(&root, "w", "approve", "abc");
    fs::create_dir_all(format!("{dir}/{}", crate::REPORT)).unwrap();

    let (code, _, err) = call(&["write", "--workdir", &dir]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("review/report.html not written: "), "{err}");
}

#[test]
fn stability_writes_its_file_and_prints_its_headline() {
    let root = TempDir::new().unwrap();
    let one = review(&root, "one", "approve", "abc");
    let two = review(&root, "two", "request_changes", "abc");
    let three = review(&root, "three", "approve", "abc");
    let out = root.path().join("stability.json").display().to_string();

    let (code, printed, err) = call(&["stability", "--out", &out, &one, &two, &three]);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(
        printed,
        "reviews=3\nflip_rate=0.333333\njaccard=1\nstable=false\nsame_snapshot=true\nwithin_limits=false\n"
    );
    let file: serde_json::Value = serde_json::from_str(&fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(file["flip_rate"], 0.333_333);
    assert_eq!(file["mode"], "approve");
}

#[test]
fn stability_warns_on_runs_of_different_states_and_names_what_did_not_read() {
    let root = TempDir::new().unwrap();
    let one = review(&root, "one", "approve", "abc");
    let two = review(&root, "two", "approve", "def");
    fs::write(format!("{two}/review/usage.json"), "not json").unwrap();
    let out = root.path().join("s.json").display().to_string();

    let (code, printed, err) = call(&["stability", "--out", &out, &one, &two]);

    assert_eq!(code, EXIT_OK);
    assert!(printed.contains("same_snapshot=false"));
    assert!(err.contains("review/usage.json does not read"), "{err}");
    assert!(err.contains("their stability means nothing"), "{err}");
}

#[test]
fn stability_fails_naming_a_file_it_could_not_write() {
    let root = TempDir::new().unwrap();
    let one = review(&root, "one", "approve", "abc");
    let out = root.path().join("missing/s.json").display().to_string();

    let (code, _, err) = call(&["stability", "--out", &out, &one, &one]);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("s.json not written: "), "{err}");
}

#[test]
fn states_prints_the_measurement_s_matrices_or_fails_naming_why() {
    let root = TempDir::new().unwrap();
    let file = root.path().join("snapshots.toml");
    fs::write(
        &file,
        "[[snapshot]]\nname = \"pr-99\"\npull = 99\n\
         base = \"cbf144c6e74833535424c54cbfd04a23d90b47b0\"\n\
         head = \"86ec49030e8e8fe2af2bc2fd9441a64167e12ab6\"\n",
    )
    .unwrap();
    let file = file.display().to_string();

    let (code, out, err) = call(&["snapshots", &file]);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(out.starts_with("snapshots={\"include\":[{"), "{out}");
    assert!(out.contains("\nsamples={\"include\":[{"), "{out}");

    fs::write(&file, "snapshot = []").unwrap();
    let (code, _, err) = call(&["snapshots", &file]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("the snapshots file holds no snapshot"),
        "{err}"
    );

    let (code, _, err) = call(&["snapshots", "/nonexistent/snapshots.toml"]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("read /nonexistent/snapshots.toml: "), "{err}");
}

#[test]
fn snapshots_keeps_the_one_named_and_validates_an_override_of_an_agent() {
    let root = TempDir::new().unwrap();
    let file = root.path().join("snapshots.toml");
    let one = |name: &str| {
        format!(
            "[[snapshot]]\nname = \"{name}\"\npull = 9\n\
             base = \"cbf144c6e74833535424c54cbfd04a23d90b47b0\"\n\
             head = \"86ec49030e8e8fe2af2bc2fd9441a64167e12ab6\"\n"
        )
    };
    fs::write(&file, format!("{}{}", one("pr-1"), one("pr-2"))).unwrap();
    let file = file.display().to_string();
    let agents = root.path().join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(agents.join("review-x.md"), "---\nmodel: opus\n---\n").unwrap();
    let tree = root.path().display().to_string();

    let (code, out, err) = call(&["snapshots", &file, "--only", "pr-2"]);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(
        out.contains("\"name\":\"pr-2\"") && !out.contains("pr-1"),
        "{out}"
    );
    assert!(out.ends_with("override=\noverride_suffix=\n"), "{out}");

    let args = [
        "snapshots",
        &file,
        "--override",
        "review-x=sonnet",
        "--tree",
        &tree,
    ];
    let (code, out, err) = call(&args);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(
        out.ends_with("override=review-x=sonnet\noverride_suffix=-review-x-sonnet\n"),
        "{out}"
    );

    for (args, want) in [
        (
            vec!["snapshots", &file, "--only", "pr-3"],
            "no snapshot named \"pr-3\"; the snapshots are pr-1, pr-2",
        ),
        (
            vec![
                "snapshots",
                &file,
                "--override",
                "review-x=gpt",
                "--tree",
                &tree,
            ],
            "override model",
        ),
        (
            vec![
                "snapshots",
                &file,
                "--override",
                "review-y=opus",
                "--tree",
                &tree,
            ],
            "no .claude/agents/review-y.md",
        ),
    ] {
        let (code, _, err) = call(&args);
        assert_eq!(code, EXIT_FAILURE, "{args:?}");
        assert!(err.contains(want), "{err}");
    }
}

#[test]
fn stability_says_why_failed_reviews_measure_nothing() {
    let root = TempDir::new().unwrap();
    let one = root.path().join("one").display().to_string();
    let two = root.path().join("two").display().to_string();
    let out = root.path().join("s.json").display().to_string();

    let (code, printed, err) = call(&["stability", "--out", &out, &one, &two]);

    assert_eq!(code, EXIT_OK);
    assert!(printed.contains("stable=false"), "{printed}");
    assert!(printed.contains("within_limits=false"), "{printed}");
    assert!(err.contains("2 of 2 reviews have no verdict"), "{err}");
}

/// Standard output that takes no write.
struct Closed;

impl Write for Closed {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("closed"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_headline_that_does_not_print_fails_the_step_and_says_so() {
    let root = TempDir::new().unwrap();
    let dirs: Vec<String> = ["one", "two", "three"]
        .iter()
        .map(|n| review(&root, n, "approve", "abc"))
        .collect();
    let out = root.path().join("stability.json").display().to_string();
    let mut args = vec!["stability".to_owned(), "--out".to_owned(), out];
    args.extend(dirs);
    let mut err = Vec::new();

    let code = run(args, &mut Closed, &mut err);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        String::from_utf8(err)
            .unwrap()
            .contains("print the headline: closed"),
        "named"
    );
}

#[test]
fn two_agreeing_reviews_of_the_three_expected_are_not_within_limits() {
    let root = TempDir::new().unwrap();
    let one = review(&root, "one", "approve", "abc");
    let two = review(&root, "two", "approve", "abc");
    let out = root.path().join("stability.json").display().to_string();

    let (code, printed, err) = call(&["stability", "--out", &out, &one, &two]);

    assert_eq!(code, EXIT_OK);
    assert!(printed.contains("within_limits=false"), "{printed}");
    assert!(printed.contains("stable=false"), "{printed}");
    assert!(
        err.contains("2 of 3 expected reviews were measured"),
        "{err}"
    );
}
