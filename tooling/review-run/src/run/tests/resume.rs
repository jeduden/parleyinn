//! The runs of a resumed review: what its resume plan keeps is not
//! started again.

use super::*;
use crate::resume::{Resume, Reuse};

/// Runs the one-specialist plan split at [`SPLIT`] as `resume` says,
/// `claude` answering as [`part_specialist`]: its runs, the progress
/// lines and the host.
fn resumed_split_run(dir: &Path, resume: &Resume) -> (Vec<AgentRun>, Vec<String>, FakeHost) {
    let host = FakeHost::new(part_specialist);
    let lines = Mutex::new(Vec::new());
    let runs = review(
        &host,
        dir,
        &plan(r#"{"review-code": ["lang-rust"]}"#),
        &known(),
        Options {
            split: SPLIT,
            ..options()
        },
        Some(resume),
        &|l| lines.lock().unwrap().push(l.to_owned()),
    )
    .unwrap();
    (runs, lines.into_inner().unwrap(), host)
}

/// A resume keeping lang-rust's part 1 as a log that read its whole
/// diff, stated `text` and answered `answer`.
fn keeping_part_one(text: &str, answer: &str) -> Resume {
    keeping_part_one_reading(text, answer, None)
}

/// [`keeping_part_one`], its one read of its diff `limit` lines long.
fn keeping_part_one_reading(text: &str, answer: &str, limit: Option<usize>) -> Resume {
    let log = RunLog {
        answered: true,
        answer: answer.to_owned(),
        texts: vec![text.to_owned(), answer.to_owned()],
        cost: 5.0,
        reads: vec![review_eval::log::ReadCall {
            path: "review/diffs/lang-rust.1.diff".to_owned(),
            limit,
            answered: true,
            ..review_eval::log::ReadCall::default()
        }],
        ..RunLog::default()
    };
    Resume {
        from: "old".to_owned(),
        reuse: [("lang-rust".to_owned(), Reuse::Parts([(1, log)].into()))].into(),
        notes: Vec::new(),
        ..Resume::default()
    }
}

#[test]
fn a_resumed_specialist_runs_only_its_parts_not_kept_and_merges_the_kept_one() {
    let dir = workdir();
    big_diff(dir.path());
    let resume = keeping_part_one(fake::FINDING, "outcome: findings — part 1 kept.");

    let (runs, lines, host) = resumed_split_run(dir.path(), &resume);

    let prompts: Vec<String> = host.calls.lock().unwrap().iter().map(prompt_of).collect();
    // The generalist's second run is asked for the place it skipped.
    assert_eq!(host.agents(), ["lang-rust", "review-code", "review-code"]);
    assert!(prompts[0].contains("you are part 2 of 2"), "{}", prompts[0]);
    let rust = &runs[0];
    assert!(rust.answered(), "{:?}", rust.failure);
    assert!(!rust.reused);
    assert_eq!((rust.parts, rust.attempts), (2, 1));
    // The kept part cost nothing this time.
    assert!((rust.log.cost - 0.01).abs() < 1e-9);
    assert!(
        lines.contains(
            &"lang-rust part 1 of 2 (specialist): reused from the earlier run".to_owned()
        ),
        "{lines:?}"
    );
    let report = fs::read_to_string(dir.path().join(report_file("lang-rust"))).unwrap();
    assert!(
        report.contains("part 1, findings — part 1 kept."),
        "{report}"
    );
    assert!(report.contains("src/part2.rs:1"), "{report}");
}

#[test]
fn a_kept_part_is_read_again_and_its_line_that_does_not_read_kept_in_no_form_by_its_part() {
    let dir = workdir();
    big_diff(dir.path());
    let bad = "src/a.rs:3 — if not addressed: a bug — ENG-999";
    let resume = keeping_part_one(bad, "outcome: findings — part 1 kept.");

    let (runs, _, host) = resumed_split_run(dir.path(), &resume);

    // The generalist's second run is asked for the place it skipped.
    assert_eq!(host.agents(), ["lang-rust", "review-code", "review-code"]);
    let rust = &runs[0];
    assert!(rust.unreadable.is_empty(), "{rust:?}");
    let kept: Vec<_> = rust.ignored.iter().filter(|l| l.no_form()).collect();
    assert_eq!(kept.len(), 1, "{rust:?}");
    assert_eq!((kept[0].part, kept[0].text.as_str()), (Some(1), bad));
    let report = fs::read_to_string(dir.path().join(report_file("lang-rust"))).unwrap();
    assert!(
        report.contains(&format!("src/a.rs:3 — in no form: {bad}")),
        "{report}"
    );
    assert!(
        report.contains(
            "part 1, none — no finding in its form stated in the run log, 1 line kept in no \
             form for its generalist"
        ),
        "{report}"
    );
}

#[test]
fn a_kept_part_is_held_to_its_reads_of_its_diff_again() {
    let dir = workdir();
    big_diff(dir.path());
    let resume = keeping_part_one_reading(fake::FINDING, "outcome: findings — kept.", Some(3));

    let (runs, _, _) = resumed_split_run(dir.path(), &resume);

    let rust = &runs[0];
    assert!(!rust.whole(), "{rust:?}");
    assert_eq!(rust.partial.len(), 1, "{:?}", rust.partial);
    assert_eq!(
        rust.partial[0],
        (
            Some(1),
            "its log shows no Read of line 4 of review/diffs/lang-rust.1.diff, of 4 lines"
                .to_owned()
        )
    );
}

#[test]
fn a_kept_part_that_read_its_diff_where_its_run_started_is_whole() {
    // The earlier run read its diff by absolute paths under its own
    // work directory, gone once a resumed review runs elsewhere.
    let dir = workdir();
    big_diff(dir.path());
    let mut resume = keeping_part_one(fake::FINDING, "outcome: findings — kept.");
    if let Some(Reuse::Parts(kept)) = resume.reuse.get_mut("lang-rust") {
        let log = kept.get_mut(&1).unwrap();
        log.cwd = "/gone/work".to_owned();
        log.reads[0].path = "/gone/work/review/diffs/lang-rust.1.diff".to_owned();
    }

    let (runs, _, _) = resumed_split_run(dir.path(), &resume);

    let rust = &runs[0];
    assert!(rust.whole(), "{rust:?}");
    assert!(rust.partial.is_empty(), "{:?}", rust.partial);
}

#[test]
fn a_kept_part_cut_off_before_it_stated_anything_is_no_whole_review() {
    let dir = workdir();
    big_diff(dir.path());
    let mut resume = keeping_part_one("I read the diff.", "");
    if let Some(Reuse::Parts(kept)) = resume.reuse.get_mut("lang-rust") {
        let log = kept.get_mut(&1).unwrap();
        log.answered = false;
        log.subtype = "error_max_turns".to_owned();
        log.texts = vec!["I read the diff.".to_owned()];
    }

    let (runs, _, _) = resumed_split_run(dir.path(), &resume);

    let rust = &runs[0];
    assert!(!rust.whole(), "{rust:?}");
    assert_eq!(
        rust.stated_nothing,
        [(Some(1), "its run ended with error_max_turns".to_owned())]
    );
}

#[test]
fn a_resume_keeping_an_agent_whole_starts_no_run_of_it() {
    let dir = workdir();
    let resume = Resume {
        from: "old".to_owned(),
        reuse: [
            (
                "lang-rust".to_owned(),
                Reuse::Whole("outcome: none — clean.".to_owned()),
            ),
            (
                "review-spec".to_owned(),
                Reuse::Whole("none — x".to_owned()),
            ),
        ]
        .into(),
        notes: Vec::new(),
        ignored: [("lang-rust".to_owned(), vec![aside()])].into(),
        ..Resume::default()
    };
    let host = FakeHost::new(fake::either);

    let runs = review(
        &host,
        dir.path(),
        &plan(DISPATCH),
        &known(),
        options(),
        Some(&resume),
        &|_| {},
    )
    .unwrap();

    let mut agents = host.agents();
    agents.sort();
    assert_eq!(
        agents,
        ["lang-markdown", "review-code", "test-engineer-unit"]
    );
    let rust = runs.iter().find(|r| r.name == "lang-rust").unwrap();
    assert!(rust.reused && rust.answered());
    assert_eq!(rust.log.answer, "outcome: none — clean.");
    assert_eq!(rust.attempts, 0);
    assert!(rust.log.cost.abs() < f64::EPSILON);
    // What it set aside in the earlier run is set aside still (I6).
    assert_eq!(rust.ignored, [aside()]);
    let spec = runs.iter().find(|r| r.name == "review-spec").unwrap();
    assert_eq!(spec.kind, Kind::Generalist);
    assert!(spec.reused);
    assert_eq!(runs.len(), 5);
}

/// A line lang-rust set aside in an earlier run.
fn aside() -> crate::reading::ReportLine {
    crate::reading::ReportLine {
        agent: "lang-rust".to_owned(),
        part: None,
        line: 1,
        text: "src/a.rs:1 — fine".to_owned(),
        why: "says all is well, which is not a finding".to_owned(),
    }
}
