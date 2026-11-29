use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use review_eval::host::{Command, Host};
use testkit::TempDir;

use super::*;
use crate::tests::checkout;

fn repo() -> Checkout {
    Checkout::new(&testkit::repo_root())
}

/// What `review-run` writes for `shape` when it assembles as ENG-40
/// says.
fn assembled_as(shape: Shape) -> Assembled {
    let mut blocking = Vec::new();
    if shape == Shape::PastTenth {
        blocking.extend(
            (1..=review_run::outcome::MOST_UNREADABLE)
                .map(|n| format!("{SPECIALIST} is in no form: `{}`", placeless(n))),
        );
        blocking.push(format!(
            "{SPECIALIST} and {PAST} more lines that do not read"
        ));
    }
    Assembled {
        report: shape.report(),
        blocking,
        summary: format!("{SET_ASIDE} of the specialists' reports (review/ignored.json)."),
        ignored: format!(r#"[{{"text": "{}"}}]"#, withdrew_nothing()),
    }
}

#[test]
fn the_checkout_s_review_run_assembles_each_report_as_its_lines_say() {
    let work = TempDir::new().unwrap();

    let problems = review_run_assembles_reports(&repo(), work.path());

    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn every_shape_has_a_name_of_its_own() {
    let names: BTreeSet<&str> = Shape::ALL.iter().map(|s| s.name()).collect();

    assert_eq!(names.len(), Shape::ALL.len());
}

#[test]
fn each_shape_states_its_lines_and_answers_its_outcome() {
    assert_eq!(
        Shape::Revised.states(),
        format!("{FIRST}\nrevised: {REVISION}")
    );
    assert_eq!(
        Shape::Withdrawn.states(),
        format!("{FIRST}\nwithdrawn: src/a.rs:1 — {REASON}")
    );
    assert_eq!(
        Shape::RevisedNothing.states(),
        format!("revised: {ELSEWHERE}")
    );
    assert_eq!(
        Shape::WithdrewNothing.states(),
        format!("{FIRST}\nwithdrawn: src/b.rs:2 — {REASON}")
    );
    assert_eq!(Shape::Moved.states(), format!("{FIRST}\n{MOVED}"));
    assert_eq!(Shape::Unanswered.states(), FIRST);
    assert_eq!(Shape::Contradicted.states(), FIRST);
    let past = Shape::PastTenth.states();
    assert_eq!(past.lines().count(), 1 + unreadable_lines());
    assert_eq!(past.lines().last(), Some(placeless(12).as_str()));

    assert_eq!(Shape::Withdrawn.answers(), NONE);
    assert_eq!(Shape::Contradicted.answers(), NONE);
    assert!(review_gate::report::outcome_line(Shape::Unanswered.answers()).is_none());
    assert_eq!(Shape::Revised.answers(), FINDINGS);
}

#[test]
fn the_lines_past_the_tenth_are_two_more() {
    assert_eq!(unreadable_lines(), 12);
    assert_eq!(
        placeless(3),
        "path:line — if not addressed: form 3 is copied — I9"
    );
    assert_eq!(moved_kept(), format!("src/a.rs:5 — in no form: {MOVED}"));
    assert_eq!(
        withdrew_nothing(),
        "note: withdrew nothing at src/b.rs:2 — the hook is never reached"
    );
}

#[test]
fn a_review_that_assembled_each_report_as_eng_40_says_has_no_problem() {
    for shape in Shape::ALL {
        let problems = shape_problems(shape, &assembled_as(shape));

        assert!(problems.is_empty(), "{}: {problems:?}", shape.name());
    }
}

#[test]
fn a_review_that_wrote_nothing_is_named_for_each_shape() {
    let nothing = Assembled::read(Path::new("/nonexistent"));
    assert_eq!(nothing, Assembled::default());

    let named: Vec<(&str, usize)> = Shape::ALL
        .iter()
        .map(|s| (s.name(), shape_problems(*s, &nothing).len()))
        .collect();

    assert_eq!(
        named,
        [
            ("revised", 1),
            ("withdrawn", 1),
            ("revised-nothing", 1),
            ("withdrew-nothing", 3),
            ("moved", 1),
            ("unanswered", 1),
            ("contradicted", 1),
            ("past-tenth", 12),
        ]
    );
    assert_eq!(
        shape_problems(Shape::Revised, &nothing),
        [format!(
            "revised: the report is \"\", not {:?}",
            format!("{REVISION}\n{FINDINGS}\n")
        )]
    );
}

#[test]
fn a_withdrawal_s_note_kept_in_the_report_or_left_uncounted_is_named() {
    let mut wrote = assembled_as(Shape::WithdrewNothing);
    wrote.report = format!("{FIRST}\n{}\n{FINDINGS}\n", withdrew_nothing());
    wrote.ignored = "[]".to_owned();
    wrote.summary = "Consulted: lang-rust.".to_owned();

    let problems = shape_problems(Shape::WithdrewNothing, &wrote);

    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[0].starts_with("withdrew-nothing: the report is "));
    assert!(problems[1].contains("is not listed in review/ignored.json"));
    assert!(problems[2].starts_with("withdrew-nothing: the note is not counted in the summary"));
}

#[test]
fn a_moved_revision_quoted_in_a_blocking_finding_is_named() {
    let mut wrote = assembled_as(Shape::Moved);
    wrote.blocking = vec![format!("{SPECIALIST} is in no form: `{MOVED}`")];

    assert_eq!(
        shape_problems(Shape::Moved, &wrote),
        [format!(
            "moved: a revision that moves a finding is a blocking finding quoting it, not kept \
             at its new place: {:?}",
            wrote.blocking
        )]
    );
}

#[test]
fn a_line_past_the_tenth_quoted_or_the_rest_uncounted_is_named() {
    let mut wrote = assembled_as(Shape::PastTenth);
    wrote.blocking.pop();
    wrote
        .blocking
        .push(format!("{SPECIALIST} is in no form: `{}`", placeless(11)));

    let problems = shape_problems(Shape::PastTenth, &wrote);

    assert_eq!(problems.len(), 2, "{problems:?}");
    assert_eq!(
        problems[0],
        "past-tenth: `path:line — if not addressed: form 11 is copied — I9`, past the first 10, \
         is quoted"
    );
    assert!(problems[1].starts_with("past-tenth: the lines past the first 10 are not counted"));
}

#[test]
fn what_review_run_wrote_is_read_from_its_work_directory() {
    let work = TempDir::new().unwrap();
    let review = work.path().join("review");
    fs::create_dir_all(review.join("reports")).unwrap();
    fs::write(review.join("reports/lang-rust.md"), FIRST).unwrap();
    fs::write(review.join("ignored.json"), "[]").unwrap();
    fs::write(
        work.path().join(review_run::OUTCOME),
        r#"{"verdict": "request_changes", "summary": "s", "findings": [
            {"path": "review/reports/lang-rust.md", "line": 0, "severity": "blocking", "body": "b"},
            {"path": "review/reports/lang-rust.md", "line": 0, "severity": "nit", "body": "n"},
            {"path": "review/", "line": 0, "severity": "blocking", "body": "r"}]}"#,
    )
    .unwrap();

    assert_eq!(
        Assembled::read(work.path()),
        Assembled {
            report: FIRST.to_owned(),
            blocking: vec!["b".to_owned()],
            summary: "s".to_owned(),
            ignored: "[]".to_owned(),
        }
    );
}

#[test]
fn a_checkout_without_the_definitions_or_a_review_that_cannot_run_is_named() {
    let (_dir, c) = checkout(&[]);
    let work = TempDir::new().unwrap();
    let problems = review_run_assembles_reports(&c, work.path());
    assert_eq!(problems.len(), Shape::ALL.len(), "{problems:?}");
    assert!(
        problems[0].starts_with("revised: read .claude/agents/lang-rust.md: "),
        "{problems:?}"
    );

    let work = TempDir::new().unwrap();
    fs::create_dir_all(work.path().join("revised/review/outcome.json")).unwrap();
    let problems = review_run_assembles_reports(&repo(), work.path());
    assert!(
        problems[0].starts_with("revised: review-run exited 1: "),
        "{problems:?}"
    );
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn the_stand_in_fails_a_run_that_logs_nowhere_or_cannot_write_its_log() {
    let work = TempDir::new().unwrap();
    let host = AssemblyHost {
        shape: Shape::Revised,
    };
    let args = ["--agent", "lang-rust"];
    let nowhere = Command::new("claude", &args, Path::new("/w"));
    assert_eq!(host.run(&nowhere).unwrap_err(), "the run logs to no file");

    let unwritable =
        Command::new("claude", &args, Path::new("/w")).logging_to(&work.path().join("no/dir"));
    assert!(host.run(&unwritable).unwrap_err().starts_with("write "));

    let version = Command::new("claude", &["--version"], Path::new("/w"));
    assert!(host.run(&version).unwrap().ok());
}
