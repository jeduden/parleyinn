use std::fs;
use std::path::Path;

use review_eval::host::{Command, Host};
use testkit::TempDir;

use super::*;
use crate::tests::checkout;

fn repo() -> Checkout {
    Checkout::new(&testkit::repo_root())
}

#[test]
fn the_checkout_s_review_run_reads_every_log_whatever_its_run_ended_with() {
    let work = TempDir::new().unwrap();

    let problems = review_run_reads_every_log(&repo(), work.path());

    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn the_checkout_s_review_run_lists_what_it_did_not_review() {
    let work = TempDir::new().unwrap();

    let problems = review_run_lists_what_it_did_not_review(&repo(), work.path());

    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn the_listed_modes_are_a_partial_read_and_a_line_that_does_not_read() {
    assert_eq!(Mode::LISTED, [Mode::Partial, Mode::Malformed]);
}

#[test]
fn nothing_listed_is_named_for_the_listed_modes_alone() {
    let problems: Vec<String> = Mode::ALL
        .iter()
        .flat_map(|mode| listed_problems(*mode, &Wrote::read(Path::new("/nonexistent"))))
        .collect();

    assert_eq!(
        problems,
        [
            "partial: a specialist that read part of its diff is not listed beside the review \
             outcome, naming the lines it did not read",
            "partial: a specialist that read part of its diff is not named not reviewed",
            "malformed: a specialist that stated a line that does not read is not listed \
             beside the review outcome, quoting it",
            "malformed: a specialist that stated a line that does not read is not named not \
             reviewed",
        ]
    );
}

#[test]
fn a_specialist_listed_and_named_not_reviewed_is_listed_whole() {
    let partial = review_run::gaps::Gap::new(SPECIALIST, None, partial_reason());
    let wrote = Wrote {
        not_reviewed: review_run::gaps::markdown(std::slice::from_ref(&partial)),
        gaps: vec![partial],
        ..Wrote::default()
    };
    let unreadable = review_run::gaps::Gap::new(
        SPECIALIST,
        None,
        format!("unreadable: it is in no form: `{MALFORMED}`"),
    );
    let malformed = Wrote {
        not_reviewed: review_run::gaps::markdown(std::slice::from_ref(&unreadable)),
        gaps: vec![unreadable],
        ..Wrote::default()
    };

    assert!(listed_problems(Mode::Partial, &wrote).is_empty());
    assert!(listed_problems(Mode::Malformed, &malformed).is_empty());
    assert_eq!(
        listed_problems(Mode::Malformed, &wrote),
        [
            "malformed: a specialist that stated a line that does not read is not listed \
             beside the review outcome, quoting it",
            "malformed: a specialist that stated a line that does not read is not named not \
             reviewed",
        ]
    );
}

#[test]
fn a_specialist_listed_for_other_lines_or_without_its_quoted_line_is_not_listed() {
    let listed = |reason: String| {
        let gap = review_run::gaps::Gap::new(SPECIALIST, None, reason);
        Wrote {
            not_reviewed: review_run::gaps::markdown(std::slice::from_ref(&gap)),
            gaps: vec![gap],
            ..Wrote::default()
        }
    };
    let other_lines = listed(format!(
        "partial: its log shows no Read of lines 1-{PART} of review/diffs/{SPECIALIST}.diff, \
         of {DIFF_LINES} lines"
    ));
    let unquoted = listed("unreadable: it is in no form".to_string());
    let unprefixed = listed(format!("it is in no form: `{MALFORMED}`"));

    assert_eq!(
        listed_problems(Mode::Partial, &other_lines),
        [
            "partial: a specialist that read part of its diff is not listed beside the review \
             outcome, naming the lines it did not read",
            "partial: a specialist that read part of its diff is not named not reviewed",
        ]
    );
    for wrote in [unquoted, unprefixed] {
        assert_eq!(
            listed_problems(Mode::Malformed, &wrote),
            [
                "malformed: a specialist that stated a line that does not read is not listed \
                 beside the review outcome, quoting it",
                "malformed: a specialist that stated a line that does not read is not named \
                 not reviewed",
            ]
        );
    }
}

#[test]
fn every_mode_has_its_own_name() {
    let names: Vec<&str> = Mode::ALL.iter().map(|m| m.name()).collect();

    assert_eq!(
        names,
        [
            "cut",
            "cut-silent",
            "deadline",
            "partial",
            "all-well",
            "off-form",
            "malformed",
            "silent"
        ]
    );
}

#[test]
fn the_endings_and_the_reading_hold_every_mode_once() {
    let split: Vec<Mode> = Mode::ENDINGS
        .iter()
        .chain(Mode::READING.iter())
        .copied()
        .collect();

    assert_eq!(split.len(), Mode::ALL.len());
    for mode in Mode::ALL {
        assert_eq!(
            split.iter().filter(|m| **m == mode).count(),
            1,
            "{}",
            mode.name()
        );
    }
}

#[test]
fn only_the_modes_given_are_run() {
    let (_dir, c) = checkout(&[]);
    let work = TempDir::new().unwrap();

    let none = review_run_reads_logs(&c, work.path(), &[]);
    let silent = review_run_reads_logs(&c, work.path(), &[Mode::Silent]);

    assert!(none.is_empty(), "{none:?}");
    assert_eq!(silent.len(), 1, "{silent:?}");
    assert!(silent[0].starts_with("read .claude/agents/"), "{silent:?}");
    assert!(work.path().join("silent").is_dir());
    for mode in Mode::ALL.into_iter().filter(|m| *m != Mode::Silent) {
        assert!(!work.path().join(mode.name()).exists(), "{}", mode.name());
    }
}

#[test]
fn nothing_written_is_named_for_every_mode() {
    let problems: Vec<String> = Mode::ALL
        .iter()
        .flat_map(|mode| mode_problems(*mode, &Wrote::read(Path::new("/nonexistent")), 0))
        .collect();

    assert_eq!(
        problems,
        [
            "cut: a specialist cut off after reading its whole diff is not consulted",
            "cut: the finding the specialist stated before it was cut off is not its report",
            "cut: a review whose cut specialist read its whole diff is not decided as any other",
            "cut: a specialist cut off after it was charged is run again",
            "cut-silent: a specialist cut off before it stated anything is not consulted",
            "cut-silent: a specialist cut off before it stated anything is not named partial",
            "cut-silent: a specialist cut off before it stated anything is not named in a \
             blocking finding",
            "cut-silent: the report of a specialist cut off before it stated anything reads as \
             a clean pass",
            "cut-silent: the gate does not post the request for changes a specialist cut off \
             before it stated anything makes",
            "cut-silent: a specialist cut off after it was charged is run again",
            "deadline: a specialist cut off after reading its whole diff is not consulted",
            "deadline: the finding the specialist stated before it was cut off is not its report",
            "deadline: a review whose cut specialist read its whole diff is not decided as any \
             other",
            "deadline: a specialist cut off after it was charged is run again",
            "partial: a specialist that read part of its diff is not consulted",
            "partial: the lines a specialist did not read are not its gap",
            "partial: the lines a specialist did not read are not named in a blocking finding",
            "partial: the gate does not post the request for changes a partial specialist makes",
            "all-well: the finding beside a line saying all is well is not kept",
            "all-well: a line saying all is well is not listed in review/ignored.json",
            "all-well: a line set aside as no finding blocks the review",
            "off-form: a finding off its form is not kept as the finding it states",
            "off-form: a finding read off its form is not listed in review/ignored.json",
            "off-form: a finding read off its form is not counted in the review's summary",
            "off-form: a finding read off its form blocks the review",
            "malformed: the finding beside a line naming no file and line is not kept",
            "malformed: a line naming no file and line is not its own blocking finding quoting it",
            "malformed: the gate does not post the request for changes a line naming no file and line makes",
            "silent: a specialist that did not run and cost nothing is not run once more",
            "silent: a specialist that did not run is not named in a blocking finding",
            "silent: the gate posts a review a dispatched specialist did not run in",
        ]
    );
}

#[test]
fn a_finding_read_off_its_form_must_be_counted_in_the_review_s_summary() {
    let wrote = |summary: &str| Wrote {
        report: format!("{OFF_FORM} — I9\n{ANSWERED}\n"),
        ignored: format!("note: read off its form: {OFF_FORM}"),
        outcome: Some(review_gate::ReviewOutcome {
            verdict: review_gate::APPROVE_VERDICT.to_owned(),
            summary: summary.to_owned(),
            findings: Vec::new(),
            ..review_gate::ReviewOutcome::default()
        }),
        gate: Ok(review_gate::APPROVE.to_owned()),
        ..Wrote::default()
    };
    let counted = " Read off its form, as the finding it states: 1 line of the specialists' \
                   reports (review/ignored.json).";

    assert!(mode_problems(Mode::OffForm, &wrote(counted), 1).is_empty());
    assert_eq!(
        mode_problems(Mode::OffForm, &wrote("Sound."), 1),
        ["off-form: a finding read off its form is not counted in the review's summary"]
    );
}

#[test]
fn a_specialist_named_not_reviewed_or_consulted_when_it_did_not_run_is_named() {
    let wrote = Wrote {
        consulted: format!("[\"{SPECIALIST}\"]"),
        gaps: vec![review_run::gaps::Gap::new(
            SPECIALIST,
            None,
            "partial: x".to_owned(),
        )],
        gate: Ok(review_gate::APPROVE.to_owned()),
        ..Wrote::default()
    };

    let cut = mode_problems(Mode::Cut, &wrote, 1);
    let silent = mode_problems(Mode::Silent, &wrote, 2);

    assert!(
        cut.contains(
            &"cut: a specialist that read its whole diff is named not reviewed".to_owned()
        ),
        "{cut:?}"
    );
    assert_eq!(
        silent,
        [
            "silent: a specialist whose log holds no model call is consulted",
            "silent: a specialist that did not run is not named in a blocking finding",
            "silent: the gate posts a review a dispatched specialist did not run in",
        ]
    );
}

#[test]
fn a_checkout_without_the_definitions_or_a_review_run_that_fails_is_named_by_mode() {
    let (_dir, c) = checkout(&[]);
    let work = TempDir::new().unwrap();

    let problems = review_run_reads_every_log(&c, work.path());

    assert_eq!(problems.len(), Mode::ALL.len(), "{problems:?}");
    assert!(
        problems[0].starts_with("read .claude/agents/"),
        "{problems:?}"
    );

    let work = TempDir::new().unwrap();
    fs::create_dir_all(work.path().join("cut/review/outcome.json")).unwrap();
    let problems = review_run_reads_every_log(&repo(), work.path());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("cut: review-run exited 1: review-run: write "),
        "{problems:?}"
    );
}

#[test]
fn a_diff_that_cannot_be_written_is_named() {
    let work = TempDir::new().unwrap();
    fs::create_dir_all(work.path().join(format!("review/diffs/{SPECIALIST}.diff"))).unwrap();

    let err = prepare(&repo(), work.path()).unwrap_err();

    assert!(err.starts_with("write "), "{err}");
}

#[test]
fn the_stand_in_fails_a_run_that_logs_nowhere_or_cannot_log() {
    let work = TempDir::new().unwrap();
    let host = LogHost::new(Mode::Cut);
    let args = ["--agent", GENERALIST];
    let nowhere = Command::new("claude", &args, work.path());

    assert_eq!(
        host.run(&nowhere),
        Err("the run logs to no file".to_owned())
    );
    let unwritable = nowhere.logging_to(&work.path().join("no/such/dir/log.jsonl"));
    assert!(host.run(&unwritable).unwrap_err().starts_with("write "));
    assert_eq!(host.runs(), 0);
}

#[test]
fn a_silent_specialist_logs_a_result_alone_and_a_partial_one_reads_its_first_lines() {
    let work = TempDir::new().unwrap();
    let prompt = format!("Read only your own diff, `review/diffs/{SPECIALIST}.diff`, alone");
    let command = Command::new("claude", &["-p", &prompt], work.path());

    let silent = review_eval::log::parse(&specialist_log(&command, Mode::Silent));
    let partial = review_eval::log::parse(&specialist_log(&command, Mode::Partial));

    assert!(silent.texts.is_empty() && silent.reads.is_empty() && silent.cost == 0.0);
    assert_eq!(partial.reads.len(), 1);
    assert_eq!(
        (partial.reads[0].offset, partial.reads[0].limit),
        (Some(1), Some(PART))
    );
    assert!(
        partial.reads[0]
            .path
            .ends_with("review/diffs/lang-rust.diff")
    );
}

#[test]
fn a_specialist_killed_at_its_deadline_logs_its_finding_and_no_result() {
    let work = TempDir::new().unwrap();
    let log = work.path().join("log.jsonl");
    let prompt = format!("Read only your own diff, `review/diffs/{SPECIALIST}.diff`, alone");
    let specialist = Command::new(
        "claude",
        &["-p", &prompt, "--agent", SPECIALIST],
        work.path(),
    )
    .logging_to(&log);
    let generalist =
        Command::new("claude", &["-p", "x", "--agent", GENERALIST], work.path()).logging_to(&log);
    let host = LogHost::new(Mode::Deadline);

    let killed = host.run(&specialist).unwrap();
    let read = review_eval::log::parse(&fs::read_to_string(&log).unwrap());
    let answered = host.run(&generalist).unwrap();

    assert!(killed.timed_out && killed.code.is_none(), "{killed:?}");
    assert!(!read.resulted && read.cost == 0.0, "{read:?}");
    assert_eq!(read.texts, [FINDING]);
    assert_eq!(read.charged().as_deref(), Some("it made 2 model calls"));
    assert!(read.ran());
    let reads: Vec<_> = read.reads.iter().map(|r| (r.offset, r.limit)).collect();
    assert_eq!(reads, [(Some(1), Some(READ)), (Some(READ + 1), Some(READ))]);
    assert!(
        !answered.timed_out && answered.code == Some(0),
        "{answered:?}"
    );
    assert_eq!(host.runs(), 1);
}
