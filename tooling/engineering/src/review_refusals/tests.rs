use super::*;
use crate::tests::checkout;

use testkit::TempDir;

fn repo() -> Checkout {
    Checkout::new(&testkit::repo_root())
}

#[test]
fn the_checkout_s_review_run_keeps_an_unknown_id_in_no_form_and_names_an_unread_line() {
    let work = TempDir::new().unwrap();

    let problems = review_run_names_what_it_refuses(&repo(), work.path());

    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn an_outcome_that_approves_naming_neither_is_named_by_part() {
    let work = TempDir::new().unwrap();
    fs::create_dir_all(work.path().join("review")).unwrap();
    fs::write(
        work.path().join("review/outcome.json"),
        r#"{"verdict": "approve", "summary": "s", "findings": []}"#,
    )
    .unwrap();
    let verdict = "the review does not request changes: approve";
    let kept = "lang-rust's report does not keep its finding citing ENG-999 at its place in no \
                form beside the one it keeps: \"\"";
    let listed = "lang-rust's finding citing ENG-999 is not listed in review/ignored.json";
    let counted = "the summary does not count lang-rust's finding citing ENG-999: s";
    let unread = "no blocking finding names review-code's finding line it cannot read";

    assert_eq!(
        outcome_problems(work.path(), &[Part::Report]),
        [verdict, kept, listed, counted]
    );
    assert_eq!(
        outcome_problems(work.path(), &[Part::Weighing]),
        [verdict, unread]
    );
    assert!(outcome_problems(work.path(), &[Part::Runs]).is_empty());
    assert_eq!(
        outcome_problems(work.path(), &Part::ALL),
        [verdict, kept, listed, counted, unread]
    );
}

#[test]
fn a_report_that_refuses_the_unknown_id_or_keeps_it_in_its_form_is_named() {
    let work = TempDir::new().unwrap();
    fs::create_dir_all(work.path().join("review/reports")).unwrap();
    let report = format!("{UNKNOWN_FINDING}\n{KNOWN_FINDING}\n");
    fs::write(work.path().join("review/reports/lang-rust.md"), &report).unwrap();
    fs::write(
        work.path().join(review_run::reading::IGNORED),
        format!(r#"[{{"text": "{UNKNOWN_FINDING}"}}]"#),
    )
    .unwrap();
    fs::write(
        work.path().join("review/outcome.json"),
        r#"{"verdict": "request_changes", "summary": "s", "findings": [
            {"path": "review/reports/lang-rust.md", "line": 0, "severity": "blocking",
             "body": "lang-rust cites ENG-999"}]}"#,
    )
    .unwrap();

    assert_eq!(
        outcome_problems(work.path(), &[Part::Report]),
        [
            "a blocking finding refuses lang-rust's finding citing ENG-999, which is its \
             generalist's to weigh"
                .to_owned(),
            format!(
                "lang-rust's report does not keep its finding citing ENG-999 at its place in no \
                 form beside the one it keeps: {report:?}"
            ),
            "the summary does not count lang-rust's finding citing ENG-999: s".to_owned(),
        ]
    );
}

#[test]
fn a_missing_outcome_is_named_by_the_parts_that_read_it() {
    let work = TempDir::new().unwrap();

    assert_eq!(
        outcome_problems(work.path(), &Part::ALL),
        ["review-run wrote no review outcome that reads"]
    );
    assert!(outcome_problems(work.path(), &[Part::Runs]).is_empty());
}

#[test]
fn only_the_parts_given_are_checked() {
    let work = TempDir::new().unwrap();
    let unread = "review-run wrote no review outcome that reads";

    assert!(part_problems(&[], work.path(), &[]).is_empty());
    assert_eq!(part_problems(&[Part::Report], work.path(), &[]), [unread]);
    assert_eq!(part_problems(&[Part::Weighing], work.path(), &[]), [unread]);
    let runs = part_problems(&[Part::Runs], work.path(), &[]);
    assert_eq!(runs.len(), 2, "{runs:?}");
    assert!(
        runs[0].starts_with("review-run ran lang-rust 0 times"),
        "{runs:?}"
    );
    assert!(
        runs[1].starts_with("the gate failed rather than posting: "),
        "{runs:?}"
    );
}

#[test]
fn a_checkout_without_the_definitions_is_named() {
    let (_dir, c) = checkout(&[]);
    let work = TempDir::new().unwrap();

    let problems = review_run_names_what_it_refuses(&c, work.path());

    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("read .claude/agents/lang-rust.md: "),
        "{problems:?}"
    );
}

#[test]
fn a_work_directory_that_cannot_be_made_or_written_is_named() {
    let work = TempDir::new().unwrap();
    fs::write(work.path().join("review"), "a file").unwrap();
    let err = prepare(&repo(), work.path()).unwrap_err();
    assert!(err.starts_with("make "), "{err}");

    let work = TempDir::new().unwrap();
    fs::create_dir_all(work.path().join("review/dispatch.json")).unwrap();
    let err = prepare(&repo(), work.path()).unwrap_err();
    assert!(err.starts_with("write "), "{err}");

    let work = TempDir::new().unwrap();
    fs::create_dir_all(work.path().join("class.txt")).unwrap();
    let err = prepare(&repo(), work.path()).unwrap_err();
    assert!(err.starts_with("write "), "{err}");
}

#[test]
fn a_review_run_that_cannot_write_its_outcome_is_named() {
    let work = TempDir::new().unwrap();
    fs::create_dir_all(work.path().join("review/outcome.json")).unwrap();

    let problems = review_run_names_what_it_refuses(&repo(), work.path());

    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("review-run exited 1: review-run: write "),
        "{problems:?}"
    );
}

#[test]
fn the_stand_in_fails_a_run_that_logs_nowhere_or_cannot_log() {
    let work = TempDir::new().unwrap();

    let generalist = Command::new("claude", &["-p", "x", "--agent", GENERALIST], work.path());
    assert_eq!(
        RefusalHost::default().run(&generalist).unwrap_err(),
        "the run logs to no file"
    );

    let specialist = Command::new("claude", &[], work.path()).logging_to(&work.path().join("x/y"));
    assert!(
        RefusalHost::default()
            .run(&specialist)
            .unwrap_err()
            .starts_with("write ")
    );
}

#[test]
fn the_stand_in_keeps_each_specialist_run_s_prompt() {
    let work = TempDir::new().unwrap();
    let host = RefusalHost::default();
    let log = work.path().join("log.jsonl");
    for (agent, prompt) in [
        (SPECIALIST, "first"),
        (GENERALIST, "weigh"),
        (SPECIALIST, "second"),
    ] {
        let c =
            Command::new("claude", &["-p", prompt, "--agent", agent], work.path()).logging_to(&log);
        host.run(&c).unwrap();
    }

    assert_eq!(host.prompts(), ["first", "second"]);
}

#[test]
fn a_specialist_run_again_after_its_report_was_refused_is_named() {
    assert!(retry_problems(&["a".to_owned()]).is_empty());
    assert_eq!(
        retry_problems(&["a".to_owned(), "b".to_owned()]),
        [
            "review-run ran lang-rust 2 times, not once after a line of its log named no file and line"
        ]
    );
    assert_eq!(
        retry_problems(&[]),
        [
            "review-run ran lang-rust 0 times, not once after a line of its log named no file and line"
        ]
    );
}

#[test]
fn a_gate_that_fails_on_what_review_run_wrote_is_named() {
    let work = TempDir::new().unwrap();

    let problems = gate_problems(work.path());

    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("the gate failed rather than posting: review-gate: read "),
        "{problems:?}"
    );
}

#[test]
fn a_gate_that_posts_an_approval_is_named() {
    let work = TempDir::new().unwrap();
    prepare(&repo(), work.path()).unwrap();
    let write = |rel: &str, text: &str| {
        let path = work.path().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "review/outcome.json",
        r#"{"verdict": "approve", "summary": "s", "findings": []}"#,
    );
    write("review/consulted.json", r#"["lang-rust", "review-code"]"#);
    write(
        "review/answers.json",
        r#"{"lang-rust": "outcome: none — fine", "review-code": "r"}"#,
    );
    write("review/reports/lang-rust.md", "outcome: none — fine\n");

    assert_eq!(
        gate_problems(work.path()),
        ["the gate posts APPROVE, not a request for changes"]
    );
}

#[test]
fn a_gate_whose_files_cannot_be_written_is_named() {
    let work = TempDir::new().unwrap();
    fs::create_dir_all(work.path().join(CHECK_RUNS)).unwrap();

    let problems = gate_problems(work.path());

    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("the gate failed rather than posting: write "),
        "{problems:?}"
    );
}
