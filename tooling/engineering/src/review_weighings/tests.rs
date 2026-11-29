use super::*;
use crate::tests::checkout;

use testkit::TempDir;

fn repo() -> Checkout {
    Checkout::new(&testkit::repo_root())
}

fn write_outcome(dir: &Path, text: &str) {
    fs::create_dir_all(dir.join("review")).unwrap();
    fs::write(dir.join(review_run::OUTCOME), text).unwrap();
}

#[test]
fn the_checkout_s_review_run_reads_a_whole_weighing_and_decides_a_partial_one() {
    let work = TempDir::new().unwrap();

    let problems = review_run_reads_whole_weighings(&repo(), work.path());

    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_whole_weighing_not_read_is_named() {
    let work = TempDir::new().unwrap();
    write_outcome(
        work.path(),
        r#"{"verdict": "request_changes", "summary": "s", "findings": []}"#,
    );

    assert_eq!(
        whole_problems(work.path()),
        [
            "a weighing stated before the final answer is not read: the review is request_changes",
            "the nit review-code stated at src/a.rs:1 before its final answer is not kept"
        ]
    );
}

#[test]
fn a_partial_weighing_passed_as_whole_is_named() {
    let work = TempDir::new().unwrap();
    write_outcome(
        work.path(),
        r#"{"verdict": "approve", "summary": "s", "findings": []}"#,
    );

    assert_eq!(
        partial_problems(work.path()),
        [
            "a partial weighing does not request changes: approve",
            "no blocking finding names src/a.rs:1, which review-code weighed nowhere",
            "review-code, whose weighing is partial, is not named as not reviewed"
        ]
    );
}

#[test]
fn a_blocking_finding_lost_to_a_later_nit_is_named() {
    let work = TempDir::new().unwrap();
    write_outcome(
        work.path(),
        r#"{"verdict": "approve", "summary": "s", "findings": [
            {"path": "src/a.rs", "line": 1, "severity": "nit", "body": "its name is long"}]}"#,
    );

    assert_eq!(
        standing_problems(work.path()),
        [
            "a blocking finding a later nit at its place follows does not request changes: \
             approve",
            "the blocking finding review-code stated at src/a.rs:1 is lost to its later nit"
        ]
    );

    write_outcome(
        work.path(),
        r#"{"verdict": "request_changes", "summary": "s", "findings": [
            {"path": "src/a.rs", "line": 1, "severity": "blocking", "body": "a hook panics"},
            {"path": "src/a.rs", "line": 1, "severity": "nit", "body": "its name is long"}]}"#,
    );
    assert!(standing_problems(work.path()).is_empty());
}

#[test]
fn a_missing_outcome_is_named_by_each_check() {
    let work = TempDir::new().unwrap();
    let missing = ["review-run wrote no review outcome that reads"];

    assert_eq!(whole_problems(work.path()), missing);
    assert_eq!(partial_problems(work.path()), missing);
    assert_eq!(standing_problems(work.path()), missing);
    assert_eq!(ranged_problems(work.path()), missing);
}

#[test]
fn a_range_holding_the_place_decided_partial_is_named() {
    let work = TempDir::new().unwrap();
    write_outcome(
        work.path(),
        r#"{"verdict": "request_changes", "summary": "s", "findings": []}"#,
    );
    fs::write(
        work.path().join(review_run::gaps::GAPS),
        r#"[{"name": "review-code", "kind": "generalist",
            "reason": "partial: weighed no finding at src/a.rs:1"}]"#,
    )
    .unwrap();

    assert_eq!(
        ranged_problems(work.path()),
        [
            "a weighing naming src/a.rs:1 in a range of 20 lines is not whole: the review is \
             request_changes",
            "review-code, whose range of 20 lines holds src/a.rs:1, is named not reviewed"
        ]
    );

    write_outcome(
        work.path(),
        r#"{"verdict": "approve", "summary": "s", "findings": []}"#,
    );
    fs::write(work.path().join(review_run::gaps::GAPS), "[]").unwrap();
    assert!(ranged_problems(work.path()).is_empty());
}

#[test]
fn a_range_s_review_whose_gaps_do_not_read_is_named() {
    let work = TempDir::new().unwrap();
    write_outcome(
        work.path(),
        r#"{"verdict": "approve", "summary": "s", "findings": []}"#,
    );

    let missing = ranged_problems(work.path());
    fs::write(work.path().join(review_run::gaps::GAPS), "{").unwrap();
    let malformed = ranged_problems(work.path());

    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(missing[0].starts_with("read "), "{missing:?}");
    assert_eq!(malformed.len(), 1, "{malformed:?}");
    assert!(
        malformed[0].starts_with("malformed gaps: "),
        "{malformed:?}"
    );
}

#[test]
fn the_ranges_hold_as_many_lines_as_the_review_covers_and_one_more() {
    let lines = |weighing: &str| {
        let (_, range) = weighing.rsplit_once("src/a.rs:").unwrap();
        let (start, end) = range.split_once('-').unwrap();
        end.parse::<usize>().unwrap() - start.parse::<usize>().unwrap() + 1
    };

    assert_eq!(lines(RANGED), review_run::outcome::MAX_RANGE);
    assert_eq!(lines(PAST_RANGE), review_run::outcome::MAX_RANGE + 1);
    assert!(lines(WIDE) > review_run::outcome::MAX_RANGE);
}

#[test]
fn a_generalist_not_told_its_report_s_file_or_given_its_text_is_named() {
    let told = "Read lang-rust's report from `review/reports/lang-rust.md`.".to_owned();
    let untold = "Weigh lang-rust's report.".to_owned();
    let given = format!("{told}\n{STATED}");

    assert_eq!(files_problems(&[]), ["review-code never ran"]);
    assert!(files_problems(std::slice::from_ref(&told)).is_empty());
    assert_eq!(
        files_problems(&[told.clone(), untold]),
        ["review-code is not told to read lang-rust's report from \
          `review/reports/lang-rust.md`"]
    );
    assert_eq!(
        files_problems(&[given]),
        ["review-code's prompt passes on lang-rust's report as text"]
    );
}

#[test]
fn a_store_missing_the_specialist_s_answer_or_holding_another_is_named() {
    let work = TempDir::new().unwrap();
    let store = work.path().join("answers");
    let (specialist, other) = ("a".repeat(64), "b".repeat(64));
    let id = work.path().join(review_run::run_id::RUN_ID);
    fs::create_dir_all(id.parent().unwrap()).unwrap();
    fs::write(
        &id,
        format!(
            r#"{{"head": null, "inputs": "x", "split": 1, "agents": {{
            "lang-rust": {{"key": "{specialist}"}}, "review-code": {{"key": "{other}"}}}}}}"#
        ),
    )
    .unwrap();

    fs::create_dir_all(&store).unwrap();
    assert_eq!(
        stored_problems(work.path(), &store, PARTIAL),
        [format!(
            "lang-rust's accepted answer was not stored as {specialist}"
        )]
    );

    fs::create_dir_all(store.join(&specialist)).unwrap();
    fs::create_dir_all(store.join(format!(".{other}.1.tmp"))).unwrap();
    assert!(stored_problems(work.path(), &store, PARTIAL).is_empty());

    let weighing = "c".repeat(64);
    fs::create_dir_all(store.join(&weighing)).unwrap();
    assert_eq!(
        stored_problems(work.path(), &store, PARTIAL),
        [format!(
            "review-code's partial weighing was stored as {weighing}"
        )]
    );
}

#[test]
fn a_store_entry_that_does_not_read_is_named() {
    let (key, weighing) = ("a".repeat(64), "c".repeat(64));
    let names = vec![
        Ok(OsString::from(&key)),
        Err(io::Error::other("an entry gone")),
        Ok(OsString::from(&weighing)),
        Ok(OsString::from(format!(".{weighing}.1.tmp"))),
    ];

    assert_eq!(
        listed_problems(Path::new("answers"), (&key, PARTIAL), names),
        [
            "read an entry of answers: an entry gone".to_owned(),
            format!("review-code's partial weighing was stored as {weighing}"),
        ]
    );
}

#[test]
fn a_store_that_cannot_be_listed_is_named() {
    let work = TempDir::new().unwrap();
    let id = work.path().join(review_run::run_id::RUN_ID);
    fs::create_dir_all(id.parent().unwrap()).unwrap();
    let key = "a".repeat(64);
    fs::write(
        &id,
        format!(
            r#"{{"head": null, "inputs": "x", "split": 1, "agents": {{"lang-rust": {{"key": "{key}"}}}}}}"#
        ),
    )
    .unwrap();
    let store = work.path().join("answers");
    fs::write(&store, "a file").unwrap();

    let problems = stored_problems(work.path(), &store, PARTIAL);

    assert_eq!(problems.len(), 2, "{problems:?}");
    assert_eq!(
        problems[0],
        format!("lang-rust's accepted answer was not stored as {key}")
    );
    assert!(problems[1].starts_with("read "), "{problems:?}");
}

#[test]
fn a_store_whose_run_id_does_not_read_is_named() {
    let work = TempDir::new().unwrap();

    let problems = stored_problems(work.path(), &work.path().join("answers"), PARTIAL);

    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("read "), "{problems:?}");
}

#[test]
fn a_specialist_run_again_or_a_partial_weighing_taken_from_the_store_is_named() {
    let ran = ["p".to_owned()];

    assert!(reused_problems(&[], &ran, PARTIAL).is_empty());
    assert_eq!(
        reused_problems(&ran, &[], PARTIAL),
        [
            "a review given the store ran lang-rust again, whose answer it holds",
            "a review given the store took review-code's partial weighing from it"
        ]
    );
}

#[test]
fn the_checkout_s_review_run_points_its_generalist_to_report_files() {
    let work = TempDir::new().unwrap();

    let problems = review_run_points_to_report_files(&repo(), work.path());

    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_review_that_cannot_run_points_to_no_report_file() {
    let (_dir, c) = checkout(&[]);
    let work = TempDir::new().unwrap();

    let problems = review_run_points_to_report_files(&c, work.path());

    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("read .claude/agents/lang-rust.md: "),
        "{problems:?}"
    );
}

#[test]
fn the_checkout_s_review_run_keeps_no_partial_weighing() {
    let work = TempDir::new().unwrap();

    let problems = review_run_keeps_no_partial_weighing(&repo(), work.path());

    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_review_with_a_store_that_cannot_run_is_named() {
    let (_dir, c) = checkout(&[]);
    let work = TempDir::new().unwrap();
    let problems = review_run_keeps_no_partial_weighing(&c, work.path());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("read .claude/agents/lang-rust.md: "),
        "{problems:?}"
    );

    let work = TempDir::new().unwrap();
    fs::create_dir_all(work.path().join("again/review/outcome.json")).unwrap();
    let problems = review_run_keeps_no_partial_weighing(&repo(), work.path());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("review-run exited 1: "),
        "{problems:?}"
    );
}

#[test]
fn a_checkout_without_the_definitions_or_a_review_that_cannot_run_is_named() {
    let (_dir, c) = checkout(&[]);
    let work = TempDir::new().unwrap();
    let problems = review_run_reads_whole_weighings(&c, work.path());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("read .claude/agents/lang-rust.md: "),
        "{problems:?}"
    );

    let work = TempDir::new().unwrap();
    fs::create_dir_all(work.path().join("whole/review/outcome.json")).unwrap();
    let problems = review_run_reads_whole_weighings(&repo(), work.path());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("review-run exited 1: "),
        "{problems:?}"
    );
}

#[test]
fn the_stand_in_fails_a_run_that_logs_nowhere_or_cannot_write_its_log() {
    let work = TempDir::new().unwrap();
    let host = WeighingHost::new(WHOLE);
    let args = ["--agent", "lang-rust"];
    let nowhere = Command::new("claude", &args, Path::new("/w"));
    assert_eq!(host.run(&nowhere).unwrap_err(), "the run logs to no file");

    let unwritable =
        Command::new("claude", &args, Path::new("/w")).logging_to(&work.path().join("no/dir"));
    assert!(host.run(&unwritable).unwrap_err().starts_with("write "));
}

#[test]
fn the_stand_in_keeps_each_run_s_prompt_by_agent() {
    let work = TempDir::new().unwrap();
    let host = WeighingHost::new(WHOLE);
    let log = work.path().join("log.jsonl");
    let run = |agent: &str, prompt: &str| {
        let args = ["-p", prompt, "--agent", agent];
        host.run(&Command::new("claude", &args, work.path()).logging_to(&log))
            .unwrap();
    };

    run(SPECIALIST, "first");
    run(GENERALIST, "weigh");
    run(SPECIALIST, "second");

    assert_eq!(host.prompts(SPECIALIST), ["first", "second"]);
    assert_eq!(host.prompts(GENERALIST), ["weigh"]);
    assert!(host.prompts("review-spec").is_empty());
}
