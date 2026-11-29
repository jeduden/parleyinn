use std::collections::BTreeSet;
use std::fs;

use review_eval::log::ReadCall;
use testkit::TempDir;

use super::*;

fn known() -> BTreeSet<String> {
    ["ENG-28".to_owned(), "I9".to_owned()].into_iter().collect()
}

fn texts(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|l| (*l).to_owned()).collect()
}

const FINDING: &str = "src/a.rs:3 — if not addressed: a hook panics — I9";

#[test]
fn a_report_keeps_what_reads_and_ends_with_the_outcome_the_specialist_answered() {
    let answer = "outcome: findings — one finding.";
    let read = read(
        ("lang-rust", None),
        &texts(&["I read the diff.", FINDING]),
        answer,
        &known(),
    );

    assert_eq!(read.report, format!("{FINDING}\n{answer}\n"));
    assert_eq!(read.answer, answer);
    assert!(read.ignored.is_empty() && read.unreadable.is_empty());
}

#[test]
fn a_line_that_is_no_finding_is_set_aside_with_why_and_the_finding_kept() {
    let read = read(
        ("lang-rust", Some(2)),
        &texts(&[FINDING, "src/b.rs:1 — no finding"]),
        "outcome: findings — one.",
        &known(),
    );

    assert_eq!(
        read.report,
        format!("{FINDING}\noutcome: findings — one.\n")
    );
    assert_eq!(
        read.ignored,
        vec![ReportLine {
            agent: "lang-rust".to_owned(),
            part: Some(2),
            line: 2,
            text: "note: all is well, not a finding: src/b.rs:1 — no finding".to_owned(),
            why: "says all is well, which is not a finding".to_owned(),
        }]
    );
}

#[test]
fn a_finding_off_its_form_is_kept_in_its_form_and_its_slip_listed_and_told_apart() {
    let near = "src/b.rs:1 — if not addressed: a drop goes uncounted, breaking ENG-28.";
    let read = read(
        ("lang-rust", None),
        &texts(&[FINDING, near, "src/c.rs:2 — no finding"]),
        "outcome: findings — two.",
        &known(),
    );

    assert_eq!(
        read.report,
        format!(
            "{FINDING}\n\
             src/b.rs:1 — if not addressed: a drop goes uncounted, breaking ENG-28. — ENG-28\n\
             outcome: findings — two.\n"
        )
    );
    assert!(read.unreadable.is_empty(), "{:?}", read.unreadable);
    // The assembled report holds the finding in its form on line 2 and
    // the note beside it on line 3, the line the review lists; the line
    // saying all is well is its line 4.
    assert_eq!(
        read.ignored[0],
        ReportLine {
            agent: "lang-rust".to_owned(),
            part: None,
            line: 3,
            text: format!("note: read off its form: {near}"),
            why: "is a finding off its form, read as the finding it states".to_owned(),
        }
    );
    assert_eq!(read.ignored[1].line, 4);
    assert!(read.ignored[0].off_form() && !read.ignored[1].off_form());
    assert!(!read.ignored[0].no_form() && !read.ignored[1].no_form());
    assert_eq!(tally(&read.ignored), (1, 1, 0));
    assert_eq!(tally(&[]), (0, 0, 0));
    assert_eq!(
        summary(&read.ignored),
        " Set aside as no finding: 1 line of the specialists' reports (review/ignored.json). \
         Read off its form, as the finding it states: 1 line of the specialists' reports \
         (review/ignored.json)."
    );
    assert_eq!(summary(&[]), "");
}

#[test]
fn a_finding_line_that_does_not_read_is_kept_in_no_form_its_place_counted_and_the_others_kept() {
    let bad = "src/c.rs:2 — if not addressed: it breaks — ENG-999";
    let read = read(
        ("lang-rust", None),
        &texts(&[FINDING, bad]),
        "outcome: findings — two.",
        &known(),
    );

    assert_eq!(
        read.report,
        format!("{FINDING}\nsrc/c.rs:2 — in no form: {bad}\noutcome: findings — two.\n")
    );
    assert!(read.unreadable.is_empty(), "{:?}", read.unreadable);
    assert_eq!(
        read.ignored,
        [ReportLine {
            agent: "lang-rust".to_owned(),
            part: None,
            line: 2,
            text: bad.to_owned(),
            why: "is in no form, kept at its place for its generalist to weigh as it states"
                .to_owned(),
        }]
    );
    assert!(read.ignored[0].no_form() && !read.ignored[0].off_form());
    assert_eq!(tally(&read.ignored), (0, 0, 1));
    assert_eq!(
        summary(&read.ignored),
        " Kept at its place in no form, for its generalist to weigh as it states: 1 line of \
         the specialists' reports (review/ignored.json)."
    );
}

#[test]
fn a_finding_line_that_does_not_read_at_no_place_is_named_and_the_others_kept() {
    let bad = "path:line — if not addressed: it breaks — ENG-02";
    let read = read(
        ("lang-rust", None),
        &texts(&[FINDING, bad]),
        "outcome: findings — two.",
        &known(),
    );

    assert_eq!(
        read.report,
        format!("{FINDING}\noutcome: findings — two.\n")
    );
    assert!(read.ignored.is_empty(), "{:?}", read.ignored);
    assert_eq!(read.unreadable.len(), 1);
    assert_eq!(read.unreadable[0].text, bad);
    assert_eq!(
        read.unreadable[0].why,
        "has a report whose line 2 names the place path:line, the form's template, not a file \
         and line"
    );
}

#[test]
fn a_missing_or_contradicted_outcome_is_derived_from_the_lines() {
    let cut = read(("lang-rust", None), &texts(&[FINDING]), "", &known());
    let none = read(
        ("lang-rust", None),
        &texts(&[FINDING]),
        "outcome: none — all well.",
        &known(),
    );

    for read in [cut, none] {
        assert_eq!(
            read.answer,
            "outcome: findings — 1 finding stated in the run log"
        );
        assert!(read.report.ends_with(&format!("{}\n", read.answer)));
    }
}

#[test]
fn a_report_with_no_outcome_line_answers_nothing() {
    assert_eq!(answer_of("src/a.rs:1 — x\n"), "");
    assert_eq!(answer_of("outcome: none — x\n"), "outcome: none — x");
}

fn reading(path: &str, offset: Option<usize>, limit: Option<usize>) -> ReadCall {
    ReadCall {
        path: path.to_owned(),
        offset,
        limit,
        answered: true,
        bad_range: false,
    }
}

/// A run's log showing `reads`, naming no directory it started in.
fn logged(reads: &[ReadCall]) -> RunLog {
    RunLog {
        reads: reads.to_vec(),
        ..RunLog::default()
    }
}

fn with_diff(stem: &str, lines: usize) -> TempDir {
    let dir = TempDir::new().unwrap();
    let diffs = dir.path().join("review/diffs");
    fs::create_dir_all(&diffs).unwrap();
    fs::write(diffs.join(format!("{stem}.diff")), "+x\n".repeat(lines)).unwrap();
    dir
}

#[test]
fn a_diff_read_whole_in_chunks_is_covered() {
    let dir = with_diff("lang-rust", 30);
    let path = dir.path().join("review/diffs/lang-rust.diff");
    let path = path.to_str().unwrap();
    let reads = [
        reading(path, None, Some(10)),
        reading("review/diffs/lang-rust.diff", Some(11), Some(20)),
    ];

    assert_eq!(uncovered(dir.path(), "lang-rust", &logged(&reads)), None);
}

#[test]
fn a_read_of_a_file_of_the_same_name_elsewhere_covers_nothing() {
    let dir = with_diff("lang-rust", 1);
    let reads = [
        reading("pr-head/review/diffs/lang-rust.diff", None, None),
        reading("/work/review/diffs/lang-rust.diff", None, None),
    ];

    assert_eq!(
        uncovered(dir.path(), "lang-rust", &logged(&reads)).unwrap(),
        "its log shows no Read of line 1 of review/diffs/lang-rust.diff, of 1 line"
    );
}

#[test]
fn a_read_under_the_work_directory_s_resolved_name_covers_its_diff() {
    let dir = with_diff("lang-rust", 1);
    let link = TempDir::new().unwrap();
    let named = link.path().join("work");
    std::os::unix::fs::symlink(dir.path(), &named).unwrap();
    let real = fs::canonicalize(dir.path())
        .unwrap()
        .join("review/diffs/lang-rust.diff");
    let reads = [reading(real.to_str().unwrap(), None, None)];

    assert_eq!(uncovered(&named, "lang-rust", &logged(&reads)), None);
}

#[test]
fn a_read_whose_path_the_file_system_resolves_to_the_diff_covers_it() {
    // A specialist that has looked through the pull request's tree may
    // climb back out of it to its diff: that is a read of its diff.
    let dir = with_diff("lang-rust", 3);
    fs::create_dir_all(dir.path().join("pr-head/docs")).unwrap();
    let absolute = dir
        .path()
        .join("pr-head/docs/../../review/diffs/lang-rust.diff");
    let reads = [
        reading("pr-head/../review/diffs/lang-rust.diff", None, Some(1)),
        reading(absolute.to_str().unwrap(), Some(2), None),
    ];

    assert_eq!(uncovered(dir.path(), "lang-rust", &logged(&reads)), None);
}

#[test]
fn a_climb_through_a_link_in_the_pull_request_s_tree_covers_nothing() {
    // The file system follows a link before the `..` after it, so a
    // link the pull request plants can make a path that reads as the
    // diff's name a file of the same name in its own tree.
    let dir = with_diff("lang-rust", 1);
    let head = dir.path().join("pr-head");
    fs::create_dir_all(head.join("a/b/c")).unwrap();
    fs::create_dir_all(head.join("a/review/diffs")).unwrap();
    fs::write(head.join("a/review/diffs/lang-rust.diff"), "+x\n").unwrap();
    std::os::unix::fs::symlink(head.join("a/b/c"), head.join("link")).unwrap();
    let reads = [reading(
        "pr-head/link/../../review/diffs/lang-rust.diff",
        None,
        None,
    )];

    assert_eq!(
        uncovered(dir.path(), "lang-rust", &logged(&reads)).unwrap(),
        "its log shows no Read of line 1 of review/diffs/lang-rust.diff, of 1 line"
    );
}

#[test]
fn a_read_under_the_directory_its_run_started_in_is_held_to_the_work_directory() {
    // A part an earlier run kept read its diff under that run's work
    // directory, which a resumed review no longer runs in.
    let dir = with_diff("lang-rust", 2);
    fs::create_dir_all(dir.path().join("pr-head/review/diffs")).unwrap();
    fs::write(
        dir.path().join("pr-head/review/diffs/lang-rust.diff"),
        "+x\n",
    )
    .unwrap();
    let started = |reads: &[ReadCall]| RunLog {
        cwd: "/gone/work".to_owned(),
        ..logged(reads)
    };
    let kept = started(&[
        reading("/gone/work/review/diffs/lang-rust.diff", None, Some(1)),
        reading(
            "/gone/work/pr-head/../review/diffs/lang-rust.diff",
            Some(2),
            None,
        ),
    ]);
    let elsewhere = started(&[reading(
        "/gone/work/pr-head/review/diffs/lang-rust.diff",
        None,
        None,
    )]);

    assert_eq!(uncovered(dir.path(), "lang-rust", &kept), None);
    assert_eq!(
        uncovered(dir.path(), "lang-rust", &elsewhere).unwrap(),
        "its log shows no Read of lines 1-2 of review/diffs/lang-rust.diff, of 2 lines"
    );
}

#[test]
fn each_range_no_read_covered_is_named() {
    let dir = with_diff("lang-rust.2", 30);
    let reads = [
        reading("review/diffs/lang-rust.2.diff", Some(5), Some(5)),
        reading("review/diffs/lang-rust.2.diff", Some(20), Some(1)),
    ];

    assert_eq!(
        uncovered(dir.path(), "lang-rust.2", &logged(&reads)).unwrap(),
        "its log shows no Read of lines 1-4, 10-19, 21-30 of review/diffs/lang-rust.2.diff, of 30 lines"
    );
}

#[test]
fn a_diff_never_read_or_read_by_another_name_is_unread_whole() {
    let dir = with_diff("lang-rust", 1);
    let reads = [reading("review/diffs/lang-markdown.diff", None, None)];

    assert_eq!(
        uncovered(dir.path(), "lang-rust", &logged(&reads)).unwrap(),
        "its log shows no Read of line 1 of review/diffs/lang-rust.diff, of 1 line"
    );
}

#[test]
fn a_diff_not_found_is_named_and_one_that_does_not_read_too() {
    // Every specialist is told to read its diff, so one that is not
    // there leaves no read of it to show: never a whole review.
    let dir = TempDir::new().unwrap();
    assert_eq!(
        uncovered(dir.path(), "lang-rust", &logged(&[])).unwrap(),
        "its diff review/diffs/lang-rust.diff was not found, so no read of it can be shown"
    );
    fs::create_dir_all(dir.path().join("review/diffs/lang-rust.diff")).unwrap();

    let why = uncovered(dir.path(), "lang-rust", &logged(&[])).unwrap();

    assert!(why.starts_with("its diff review/diffs/lang-rust.diff does not read: "));
}

#[test]
fn an_empty_diff_has_nothing_to_cover() {
    let dir = with_diff("lang-rust", 0);

    assert_eq!(uncovered(dir.path(), "lang-rust", &logged(&[])), None);
}

#[test]
fn a_report_line_reads_back_as_written_without_a_part_when_whole() {
    let line = ReportLine {
        agent: "lang-rust".to_owned(),
        part: None,
        line: 1,
        text: "t".to_owned(),
        why: "w".to_owned(),
    };
    let json = serde_json::to_string(&line).unwrap();

    assert!(!json.contains("part"));
    assert_eq!(serde_json::from_str::<ReportLine>(&json).unwrap(), line);
}

/// A run's log that stated `lines`, then ended as `subtype` answering
/// `answer`.
fn ended(lines: &[&str], subtype: &str, answer: &str) -> RunLog {
    RunLog {
        answered: subtype == "success",
        subtype: subtype.to_owned(),
        answer: answer.to_owned(),
        texts: texts(lines),
        ..RunLog::default()
    }
}

#[test]
fn a_run_cut_off_before_it_stated_anything_is_marked_and_never_ends_a_clean_report() {
    for log in [
        ended(
            &["I read the diff.", "Now the context."],
            "error_max_turns",
            "",
        ),
        ended(&[], "success", ""),
    ] {
        let read = read_run(("lang-rust", None), &log, &known());

        assert!(read.stated_nothing, "{log:?}");
        assert_eq!(read.answer, CUT_BEFORE_STATING);
        assert_eq!(read.report, format!("{CUT_BEFORE_STATING}\n"));
    }
}

#[test]
fn a_run_cut_off_after_it_stated_a_line_or_an_outcome_is_read_as_it_stands() {
    let finding = read_run(
        ("lang-rust", None),
        &ended(&[FINDING], "error_max_turns", ""),
        &known(),
    );
    assert!(!finding.stated_nothing);
    assert_eq!(
        finding.answer,
        "outcome: findings — 1 finding stated in the run log"
    );
    let outcome = read_run(
        ("lang-rust", None),
        &ended(&["outcome: none — all holds."], "error_max_turns", ""),
        &known(),
    );
    // The outcome it stated, not its answer, gives none, as its lines do.
    assert!(!outcome.stated_nothing);
    assert_eq!(
        outcome.answer,
        "outcome: none — nothing stated in the run log"
    );
    // A run that ended with its answer stated something.
    let answered = read_run(
        ("lang-rust", None),
        &ended(&[], "success", "outcome: none — clean."),
        &known(),
    );
    assert!(!answered.stated_nothing);
    assert_eq!(answered.answer, "outcome: none — clean.");
}
