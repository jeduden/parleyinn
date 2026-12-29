use std::fs;

use testkit::TempDir;

use super::*;

fn artifact(id: u64, name: &str, at: &str, run: u64, expired: bool) -> String {
    format!(
        r#"{{"id":{id},"name":"{name}","expired":{expired},"created_at":"{at}","workflow_run":{{"id":{run}}}}}"#
    )
}

fn listing(items: &[String]) -> String {
    format!(
        r#"{{"total_count":{},"artifacts":[{}]}}"#,
        items.len(),
        items.join(",")
    )
}

fn runs(items: &[(u64, &str, &str)]) -> String {
    let rows: Vec<String> = items
        .iter()
        .map(|(id, path, event)| format!(r#"{{"id":{id},"path":"{path}","event":"{event}"}}"#))
        .collect();
    format!("[{}]", rows.join(","))
}

const NAME: &str = "review-findings-pr-7";
const REVIEW: &str = ".github/workflows/review.yml";

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|a| (*a).to_owned()).collect()
}

fn run_with(list: &[&str]) -> (u8, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run(&args(list), &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn the_name_is_the_pull_requests_number_and_nothing_else() {
    assert_eq!(name("7").unwrap(), NAME);
    assert_eq!(name("1204").unwrap(), "review-findings-pr-1204");
    for bad in ["", "7a", "-7", "7/8", "a b", "../7"] {
        assert!(name(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_newest_artifact_from_main_s_review_workflow_is_taken() {
    let a = listing(&[
        artifact(10, NAME, "2026-11-01T10:00:00Z", 100, false),
        artifact(12, NAME, "2026-11-01T12:00:00Z", 120, false),
        artifact(11, NAME, "2026-11-01T11:00:00Z", 110, false),
    ]);
    let r = runs(&[
        (100, REVIEW, "workflow_run"),
        (110, REVIEW, "issue_comment"),
        (120, REVIEW, "workflow_run"),
    ]);
    assert_eq!(
        select("7", &a, &r).unwrap(),
        Selection {
            artifact: Some(12),
            skipped: 0
        }
    );
}

#[test]
fn an_artifact_of_the_name_from_another_workflow_is_skipped_and_counted() {
    let a = listing(&[
        artifact(12, NAME, "2026-11-01T12:00:00Z", 120, false),
        artifact(11, NAME, "2026-11-01T11:00:00Z", 110, false),
    ]);
    let r = runs(&[
        (120, ".github/workflows/ci.yml", "workflow_run"),
        (110, REVIEW, "workflow_run"),
    ]);
    assert_eq!(
        select("7", &a, &r).unwrap(),
        Selection {
            artifact: Some(11),
            skipped: 1
        }
    );
}

#[test]
fn a_run_on_the_pull_requests_own_definition_is_skipped() {
    // The pull request may rename its own workflow to review.yml; its
    // event is `pull_request`, never one main's definition runs on.
    let a = listing(&[artifact(12, NAME, "2026-11-01T12:00:00Z", 120, false)]);
    for event in ["pull_request", "push", "workflow_dispatch", "schedule"] {
        let r = runs(&[(120, REVIEW, event)]);
        assert_eq!(
            select("7", &a, &r).unwrap(),
            Selection {
                artifact: None,
                skipped: 1
            },
            "{event}"
        );
    }
}

#[test]
fn a_path_with_a_ref_suffix_is_read_by_the_path_before_it() {
    let a = listing(&[artifact(12, NAME, "2026-11-01T12:00:00Z", 120, false)]);
    let ok = runs(&[(
        120,
        ".github/workflows/review.yml@refs/heads/main",
        "workflow_run",
    )]);
    assert_eq!(select("7", &a, &ok).unwrap().artifact, Some(12));
    let other = runs(&[(
        120,
        ".github/workflows/review.yml.evil@main",
        "workflow_run",
    )]);
    assert_eq!(select("7", &a, &other).unwrap().artifact, None);
}

#[test]
fn an_artifact_whose_run_is_unknown_is_skipped() {
    let a = listing(&[artifact(12, NAME, "2026-11-01T12:00:00Z", 120, false)]);
    assert_eq!(
        select("7", &a, "[]").unwrap(),
        Selection {
            artifact: None,
            skipped: 1
        }
    );
    let no_run = r#"{"artifacts":[{"id":5,"name":"review-findings-pr-7","created_at":"2026-11-01T12:00:00Z"}]}"#;
    assert_eq!(select("7", no_run, "[]").unwrap().skipped, 1);
}

#[test]
fn an_expired_artifact_and_another_pull_requests_are_not_taken_nor_counted() {
    let a = listing(&[
        artifact(12, NAME, "2026-11-01T12:00:00Z", 120, true),
        artifact(
            11,
            "review-findings-pr-8",
            "2026-11-01T11:00:00Z",
            110,
            false,
        ),
        artifact(10, "review-reports", "2026-11-01T10:00:00Z", 100, false),
    ]);
    let r = runs(&[
        (120, REVIEW, "workflow_run"),
        (110, REVIEW, "workflow_run"),
        (100, REVIEW, "workflow_run"),
    ]);
    assert_eq!(
        select("7", &a, &r).unwrap(),
        Selection {
            artifact: None,
            skipped: 0
        }
    );
}

#[test]
fn none_qualifying_is_a_selection_with_no_artifact() {
    assert_eq!(
        select("7", &listing(&[]), "[]").unwrap(),
        Selection {
            artifact: None,
            skipped: 0
        }
    );
}

#[test]
fn a_newer_artifact_wins_over_a_higher_id_with_an_older_time() {
    let a = listing(&[
        artifact(99, NAME, "2026-11-01T09:00:00Z", 100, false),
        artifact(5, NAME, "2026-11-01T12:00:00Z", 120, false),
    ]);
    let r = runs(&[(100, REVIEW, "workflow_run"), (120, REVIEW, "workflow_run")]);
    assert_eq!(select("7", &a, &r).unwrap().artifact, Some(5));
}

#[test]
fn inputs_that_do_not_read_are_errors() {
    assert!(
        select("7", "not json", "[]")
            .unwrap_err()
            .contains("artifacts")
    );
    assert!(
        select("7", &listing(&[]), "{")
            .unwrap_err()
            .contains("runs")
    );
    assert!(select("x", &listing(&[]), "[]").is_err());
}

#[test]
fn the_lines_name_the_artifact_and_the_count_for_the_job_s_outputs() {
    let found = Selection {
        artifact: Some(12),
        skipped: 2,
    };
    assert_eq!(found.lines(), "previous_artifact=12\nprevious_skipped=2\n");
    let none = Selection {
        artifact: None,
        skipped: 0,
    };
    assert_eq!(none.lines(), "previous_artifact=\nprevious_skipped=0\n");
}

#[test]
fn a_findings_file_that_reads_passes_and_one_that_does_not_is_named() {
    check("[]").unwrap();
    assert!(check("{").unwrap_err().contains("malformed findings"));
    let big = format!("[{}]", " ".repeat(MAX_BYTES));
    assert!(check(&big).unwrap_err().contains("past"));
}

#[test]
fn a_findings_file_of_exactly_the_size_limit_passes() {
    let at = format!("[{}]", " ".repeat(MAX_BYTES - 2));
    assert_eq!(at.len(), MAX_BYTES);
    check(&at).unwrap();
    let past = format!("[{}]", " ".repeat(MAX_BYTES - 1));
    assert_eq!(past.len(), MAX_BYTES + 1);
    assert!(check(&past).unwrap_err().contains("past"));
}

#[test]
fn the_previous_command_is_found_past_the_summary_flag() {
    assert_eq!(
        subcommand(&args(&["--summary=s", "previous", "check", "f"])),
        Some(args(&["check", "f"]))
    );
    assert_eq!(subcommand(&args(&["previous"])), Some(Vec::new()));
    assert_eq!(subcommand(&args(&["--workdir", "previous"])), None);
    assert_eq!(subcommand(&[]), None);
}

#[test]
fn select_prints_the_outputs_and_exits_ok() {
    let dir = TempDir::new().unwrap();
    let a = dir.path().join("a.json");
    let r = dir.path().join("r.json");
    fs::write(
        &a,
        listing(&[artifact(12, NAME, "2026-11-01T12:00:00Z", 120, false)]),
    )
    .unwrap();
    fs::write(&r, runs(&[(120, REVIEW, "workflow_run")])).unwrap();
    let (code, out, err) = run_with(&[
        "select",
        "--pull",
        "7",
        "--artifacts",
        a.to_str().unwrap(),
        "--runs",
        r.to_str().unwrap(),
    ]);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(out, "previous_artifact=12\nprevious_skipped=0\n");
}

#[test]
fn select_fails_naming_a_file_that_does_not_read() {
    let (code, out, err) = run_with(&[
        "select",
        "--pull",
        "7",
        "--artifacts",
        "/nonexistent/a",
        "--runs",
        "/nonexistent/r",
    ]);
    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("/nonexistent/a"), "{err}");
}

#[test]
fn check_exits_ok_on_findings_and_names_a_broken_file() {
    let dir = TempDir::new().unwrap();
    let good = dir.path().join("good.json");
    let bad = dir.path().join("bad.json");
    fs::write(&good, "[]").unwrap();
    fs::write(&bad, "{").unwrap();
    assert_eq!(run_with(&["check", good.to_str().unwrap()]).0, EXIT_OK);
    let (code, _, err) = run_with(&["check", bad.to_str().unwrap()]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains(bad.to_str().unwrap()), "{err}");
    assert!(err.contains("malformed findings"), "{err}");
    let (code, _, err) = run_with(&["check", "/nonexistent/f"]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("/nonexistent/f"), "{err}");
}

#[test]
fn a_command_line_that_is_wrong_is_a_usage_error() {
    for list in [
        &["select"][..],
        &["select", "--pull", "7"],
        &["select", "--bogus"],
        &["select", "--pull"],
        &["check"],
        &["check", "a", "b"],
        &["unknown"],
        &[],
    ] {
        let (code, _, err) = run_with(list);
        assert_eq!(code, EXIT_USAGE, "{list:?}");
        assert!(err.contains("usage: review-run previous"), "{err}");
    }
}

/// A writer that refuses everything.
struct Refuses;

impl Write for Refuses {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("no room"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn an_output_that_cannot_be_written_is_a_failure_that_says_so() {
    let dir = TempDir::new().unwrap();
    let a = dir.path().join("a.json");
    let r = dir.path().join("r.json");
    fs::write(&a, listing(&[])).unwrap();
    fs::write(&r, "[]").unwrap();
    let mut err = Vec::new();
    let code = run(
        &args(&[
            "select",
            "--pull",
            "7",
            "--artifacts",
            a.to_str().unwrap(),
            "--runs",
            r.to_str().unwrap(),
        ]),
        &mut Refuses,
        &mut err,
    );
    assert_eq!(code, EXIT_FAILURE);
    assert!(String::from_utf8(err).unwrap().contains("no room"));
}

#[test]
fn an_artifact_with_no_time_is_read_and_ranks_last() {
    let a = r#"{"artifacts":[
        {"id":5,"name":"review-findings-pr-7","created_at":null,"workflow_run":{"id":50}},
        {"id":4,"name":"review-findings-pr-7","created_at":"2026-11-01T09:00:00Z","workflow_run":{"id":40}}]}"#;
    let r = runs(&[(50, REVIEW, "workflow_run"), (40, REVIEW, "workflow_run")]);
    assert_eq!(select("7", a, &r).unwrap().artifact, Some(4));
}

#[test]
fn an_artifact_from_an_issue_comment_run_is_taken_when_it_alone_qualifies() {
    let a = listing(&[artifact(7, NAME, "2026-11-01T10:00:00Z", 70, false)]);
    let r = runs(&[(70, REVIEW, "issue_comment")]);
    assert_eq!(
        select("7", &a, &r).unwrap(),
        Selection {
            artifact: Some(7),
            skipped: 0
        }
    );
}

/// The one name every review of pull request 7 keeps what it spent
/// under, each attempt of a run its own artifact.
const SPEND_NAME: &str = "review-spend-pr-7";

#[test]
fn every_spend_artifact_from_main_s_review_workflow_is_taken_each_attempt_apart() {
    let a = listing(&[
        artifact(15, SPEND_NAME, "2026-11-01T14:00:00Z", 150, false),
        artifact(18, SPEND_NAME, "2026-11-01T14:30:00Z", 150, false),
        artifact(14, SPEND_NAME, "2026-11-01T13:00:00Z", 140, false),
        artifact(13, SPEND_NAME, "2026-11-01T12:30:00Z", 130, false),
        artifact(11, SPEND_NAME, "2026-11-01T12:10:00Z", 110, false),
        artifact(16, SPEND_NAME, "2026-11-01T15:00:00Z", 999, false),
        artifact(12, NAME, "2026-11-01T12:00:00Z", 130, false),
        artifact(10, SPEND_NAME, "2026-11-01T10:00:00Z", 130, true),
        r#"{"id":17,"name":"review-spend-pr-7","expired":false}"#.to_owned(),
    ]);
    let r = runs(&[
        (150, REVIEW, "issue_comment"),
        (140, REVIEW, "pull_request"),
        (130, REVIEW, "workflow_run"),
        (110, REVIEW, "workflow_run"),
    ]);

    // 15 and 18 are two attempts of one run, each its own review; 14 ran
    // on the pull request's definition, 16's run is unknown and 17 names
    // no run; 10 expired, 12 is the findings'.
    assert_eq!(
        spends("7", &a, &r).unwrap(),
        Spends {
            artifacts: vec![11, 13, 15, 18],
            skipped: 3
        }
    );
}

#[test]
fn what_a_run_and_a_rerun_of_its_failed_jobs_kept_under_one_name_are_both_taken() {
    // As GitHub lists the two `ci-timings` of CI run 51461111208, one from
    // each attempt: one name and one run, told apart by the id alone.
    let run = 51_461_111_208;
    let rerun = artifact(
        17_720_198_161,
        SPEND_NAME,
        "2026-12-24T00:00:44Z",
        run,
        false,
    );
    let first = artifact(
        17_718_742_241,
        SPEND_NAME,
        "2026-12-23T23:50:01Z",
        run,
        false,
    );

    let got = spends(
        "7",
        &listing(&[rerun, first]),
        &runs(&[(run, REVIEW, "workflow_run")]),
    )
    .unwrap();

    assert_eq!(got.artifacts, [17_718_742_241, 17_720_198_161]);
}

#[test]
fn a_spend_artifact_is_one_of_the_pull_request_s_only_by_its_whole_name() {
    for name in [
        "review-spend-pr-",
        "review-spend-pr-71",
        "review-spend-pr-7x",
        "review-spend-pr-7-a1",
        "xreview-spend-pr-7",
        "review-findings-pr-7",
    ] {
        let a = listing(&[artifact(1, name, "2026-11-01T12:00:00Z", 130, false)]);
        let r = runs(&[(130, REVIEW, "workflow_run")]);

        let got = spends("7", &a, &r).unwrap();

        assert_eq!(got.artifacts, Vec::<u64>::new(), "{name}");
        assert_eq!(got.skipped, 0, "{name}");
    }
}

#[test]
fn an_artifact_a_listing_names_twice_is_summed_once() {
    let a = listing(&[
        artifact(13, SPEND_NAME, "2026-11-01T12:30:00Z", 130, false),
        artifact(13, SPEND_NAME, "2026-11-01T12:30:00Z", 130, false),
    ]);
    let r = runs(&[(130, REVIEW, "workflow_run")]);

    assert_eq!(spends("7", &a, &r).unwrap().artifacts, [13]);
}

#[test]
fn more_spend_artifacts_than_a_review_sums_are_refused_naming_how_many() {
    let items: Vec<String> = (1..=1001)
        .map(|id| artifact(id, SPEND_NAME, "2026-11-01T12:00:00Z", 130, false))
        .collect();
    let r = runs(&[(130, REVIEW, "workflow_run")]);

    let err = spends("7", &listing(&items), &r).unwrap_err();

    assert_eq!(
        err,
        "1001 earlier reviews of pull request 7 kept what they spent, past the 1000 a review sums"
    );
    assert_eq!(
        spends("7", &listing(&items[..1000]), &r)
            .unwrap()
            .artifacts
            .len(),
        1000,
        "a long-lived pull request's hundreds of reviews are all summed"
    );
    assert!(spends("x", "{}", "[]").is_err());
    assert!(spends("7", "{", "[]").is_err());
    assert!(spends("7", r#"{"artifacts":[]}"#, "[").is_err());
}

#[test]
fn the_spend_lines_name_every_artifact_space_apart() {
    let picked = Spends {
        artifacts: vec![3, 5],
        skipped: 1,
    };
    assert_eq!(picked.lines(), "spend_artifacts=3 5\nprevious_skipped=1\n");
    let none = Spends {
        artifacts: Vec::new(),
        skipped: 0,
    };
    assert_eq!(none.lines(), "spend_artifacts=\nprevious_skipped=0\n");
}

#[test]
fn select_of_spend_names_every_artifact_by_the_same_origin_rule() {
    let dir = TempDir::new().unwrap();
    let a = dir.path().join("a.json");
    let r = dir.path().join("r.json");
    fs::write(
        &a,
        listing(&[
            artifact(14, SPEND_NAME, "2026-11-01T13:00:00Z", 140, false),
            artifact(13, SPEND_NAME, "2026-11-01T12:30:00Z", 130, false),
            artifact(15, SPEND_NAME, "2026-11-01T14:00:00Z", 130, false),
            artifact(12, NAME, "2026-11-01T12:00:00Z", 130, false),
            artifact(16, "review-usage-7", "2026-11-01T12:10:00Z", 130, false),
            artifact(17, "review-usage-7", "2026-11-01T12:20:00Z", 140, false),
        ]),
    )
    .unwrap();
    fs::write(
        &r,
        runs(&[(140, REVIEW, "pull_request"), (130, REVIEW, "workflow_run")]),
    )
    .unwrap();
    let line = |extra: &[&str]| {
        let mut list = vec![
            "select",
            "--pull",
            "7",
            "--artifacts",
            a.to_str().unwrap(),
            "--runs",
            r.to_str().unwrap(),
        ];
        list.extend(extra);
        run_with(&list)
    };

    assert_eq!(
        line(&["--of", "spend"]),
        (
            EXIT_OK,
            "spend_artifacts=13 15\nprevious_skipped=1\n".to_owned(),
            String::new()
        )
    );
    // The newest usage report from a run of main's workflow.
    assert_eq!(
        line(&["--of", "usage"]).1,
        "previous_artifact=16\nprevious_skipped=1\n"
    );
    assert_eq!(
        line(&["--of", "findings"]).1,
        "previous_artifact=12\nprevious_skipped=0\n"
    );
    assert_eq!(line(&[]).1, "previous_artifact=12\nprevious_skipped=0\n");
    for (extra, want) in [
        (
            &["--of", "costs"][..],
            "--of \"costs\" is neither findings, spend nor usage",
        ),
        (
            &["--except-run", "150"],
            "unknown argument \"--except-run\"",
        ),
    ] {
        let (code, _, err) = line(extra);
        assert_eq!(code, EXIT_USAGE, "{extra:?}");
        assert!(err.contains(want), "{err}");
    }
    assert_eq!(name_of(SPEND, "7").unwrap(), "review-spend-pr-7");
}

#[test]
fn spend_sums_what_earlier_reviews_spent_and_names_a_file_that_does_not_read() {
    let dir = TempDir::new().unwrap();
    let one = dir.path().join("one.json");
    let two = dir.path().join("two.json");
    let bad = dir.path().join("bad.json");
    fs::write(&one, crate::spend::text(1.25)).unwrap();
    fs::write(&two, crate::spend::text(0.5)).unwrap();
    fs::write(&bad, "{\"spent_usd\": ").unwrap();
    let path = |p: &std::path::Path| p.to_str().unwrap().to_owned();

    assert_eq!(
        run_with(&["spend", &path(&one)]),
        (EXIT_OK, "spent_before=1.25\n".to_owned(), String::new())
    );
    assert_eq!(
        run_with(&["spend", &path(&one), &path(&two)]).1,
        "spent_before=1.75\n"
    );
    let (code, out, err) = run_with(&["spend", &path(&one), &path(&bad)]);
    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(
        err.contains(&format!("{}: the spend file does not read", bad.display())),
        "{err}"
    );
    let (code, _, err) = run_with(&["spend", "/nonexistent/s"]);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("read /nonexistent/s"), "{err}");
    let (code, _, err) = run_with(&["spend"]);
    assert_eq!(code, EXIT_USAGE);
    assert!(err.contains("spend needs a FILE or more"), "{err}");
}

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";

/// An earlier review's directory that kept a verdict of [`HEAD`], and a
/// dispatch file beside it.
fn kept_review() -> (TempDir, String, String) {
    let dir = TempDir::new().unwrap();
    let dispatch = r#"{"review-code": ["lang-rust"]}"#;
    for (name, text) in [
        (
            "run-id.json",
            format!(r#"{{"head":"{HEAD}","inputs":"i","split":1,"agents":{{}}}}"#),
        ),
        ("gaps.json", "[]".to_owned()),
        ("dispatch.json", dispatch.to_owned()),
        (
            "raised.json",
            r#"{"outcome":{"verdict":"request_changes","summary":"fine","findings":[]},
                "rulable":[{"handle":"0a1b2c3d4e5f","finding":
                {"path":"a.rs","line":3,"severity":"blocking","body":"x"}}]}"#
                .to_owned(),
        ),
        (
            "consulted.json",
            r#"["lang-rust","review-code"]"#.to_owned(),
        ),
    ] {
        fs::write(dir.path().join(name), text).unwrap();
    }
    let now = dir.path().join("now.json").display().to_string();
    fs::write(&now, dispatch).unwrap();
    let at = dir.path().display().to_string();
    (dir, at, now)
}

#[test]
fn verdict_says_whether_the_earlier_review_stands_for_this_head() {
    let (dir, at, now) = kept_review();
    let none = dir.path().join("none.json").display().to_string();
    fs::write(&none, r#"{"comments":[],"refused":0}"#).unwrap();
    let other = "89abcdef0123456789abcdef0123456789abcdef";

    assert_eq!(
        run_with(&[
            "verdict",
            "--dir",
            &at,
            "--head",
            HEAD,
            "--dispatch",
            &now,
            "--rulings",
            &none
        ]),
        (EXIT_OK, "reused=true\n".to_owned(), String::new())
    );
    let (code, out, _) = run_with(&[
        "verdict",
        "--head",
        other,
        "--dispatch",
        &now,
        "--dir",
        &at,
        "--rulings",
        &none,
    ]);
    assert_eq!(code, EXIT_OK);
    assert_eq!(
        out,
        format!("reused=false\nwhy=the earlier review was of {HEAD}, not {other}\n")
    );
}

#[test]
fn verdict_refuses_a_wrong_command_line_and_names_a_file_it_cannot_read() {
    let (dir, at, now) = kept_review();
    let none = dir.path().join("none.json").display().to_string();
    fs::write(&none, r#"{"comments":[],"refused":0}"#).unwrap();

    for (bad, why) in [
        (
            vec!["verdict", "--dir", &at, "--head", HEAD],
            "verdict needs --dir, --head, --dispatch and --rulings",
        ),
        (
            vec!["verdict", "--dir", &at, "--head"],
            "--head needs a value",
        ),
        (
            vec!["verdict", "--nope", "x"],
            "unknown argument \"--nope\"",
        ),
        (
            vec![
                "verdict",
                "--dir",
                &at,
                "--head",
                "main",
                "--dispatch",
                &now,
                "--rulings",
                &none,
            ],
            "--head \"main\" is no commit id",
        ),
    ] {
        let (code, out, err) = run_with(&bad);
        assert_eq!((code, out.as_str()), (EXIT_USAGE, ""), "{bad:?}");
        assert!(err.contains(why), "{err}");
    }
    let gone = dir.path().join("gone.json").display().to_string();
    for (dispatch, rulings) in [(&gone, &none), (&now, &gone)] {
        assert_eq!(
            run_with(&[
                "verdict",
                "--dir",
                &at,
                "--head",
                HEAD,
                "--dispatch",
                dispatch,
                "--rulings",
                rulings,
            ]),
            (
                EXIT_FAILURE,
                String::new(),
                format!(
                    "review-run previous: read {gone}: No such file or directory (os error 2)\n"
                )
            )
        );
    }
}

#[test]
fn settle_applies_the_rulings_as_they_stand_to_the_outcome_an_earlier_review_raised() {
    let (dir, at, _) = kept_review();
    let rulings = dir.path().join("rulings.json");
    let file = rulings.display().to_string();
    let outcome = || {
        let text = fs::read_to_string(dir.path().join("outcome.json")).unwrap();
        review_gate::parse_outcome(&text).unwrap()
    };
    let ruling = r#"{"at":"2026-01-01T00:00:00Z","body":"ruling: 0a1b2c3d4e5f accepted — fine"}"#;
    for (comments, settled, verdict) in [
        (ruling, 1, "approve"),
        // The comment is gone: what it settled is open again.
        ("", 0, "request_changes"),
    ] {
        fs::write(
            &rulings,
            format!(r#"{{"comments":[{comments}],"refused":0}}"#),
        )
        .unwrap();

        let (code, out, err) = run_with(&["settle", "--dir", &at, "--rulings", &file]);

        assert_eq!((code, err.as_str()), (EXIT_OK, ""));
        assert_eq!(
            out,
            format!("verdict={verdict}\nsettled={settled}\nrulings_ignored=0\n")
        );
        assert_eq!(outcome().verdict, verdict);
    }
}

#[test]
fn settle_refuses_a_wrong_command_line_and_names_a_file_it_cannot_read_or_write() {
    let (dir, at, _) = kept_review();
    let rulings = dir.path().join("rulings.json");
    let file = rulings.display().to_string();
    for (bad, why) in [
        (
            vec!["settle", "--dir", &at],
            "settle needs --dir and --rulings",
        ),
        (vec!["settle", "--dir"], "--dir needs a value"),
        (vec!["settle", "--nope", "x"], "unknown argument \"--nope\""),
    ] {
        let (code, out, err) = run_with(&bad);
        assert_eq!((code, out.as_str()), (EXIT_USAGE, ""), "{bad:?}");
        assert!(err.contains(why), "{err}");
    }
    let settle = || {
        let (code, out, err) = run_with(&["settle", "--dir", &at, "--rulings", &file]);
        assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{err}");
        err
    };
    let err = settle();
    assert!(err.contains(&format!("read {file}")), "{err}");
    fs::write(&rulings, "{").unwrap();
    let err = settle();
    assert!(err.contains(&format!("{file}: malformed rulings")), "{err}");
    fs::write(&rulings, r#"{"comments":[],"refused":0}"#).unwrap();
    fs::create_dir(dir.path().join("outcome.json")).unwrap();
    assert_eq!(
        settle(),
        format!("review-run previous: write {at}/outcome.json: Is a directory (os error 21)\n")
    );
    fs::write(dir.path().join("raised.json"), "{").unwrap();
    let err = settle();
    let malformed = format!("{at}/raised.json: malformed review outcome as raised: ");
    assert!(err.contains(&malformed), "{err}");
    fs::remove_file(dir.path().join("raised.json")).unwrap();
    assert_eq!(
        settle(),
        format!(
            "review-run previous: read {at}/raised.json: No such file or directory (os error 2)\n"
        )
    );
}
