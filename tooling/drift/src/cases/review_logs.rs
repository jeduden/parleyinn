//! The drifts of the review's reading of every run's log (ENG-40,
//! ENG-39, I6): a run cut off read as one that did not run, so what it
//! found is lost (ENG-39); a specialist's reads of its diff no longer
//! weighed, so a partial review reads as whole; the lines set aside as
//! no finding left uncounted; a finding-shaped line that does not read
//! and names no file and line dropped unseen; the findings beside a
//! line that does not read discarded with it; a run whose log holds no
//! model call taken as one that ran, and a run cut off before it stated
//! any line or an outcome taken for a clean pass, by the review or by
//! the grader, and a part that did not run left out of the review the
//! parts check runs end to end (ENG-39); a specialist that only left
//! lines of its diff unread counted toward the mass failure (ENG-38);
//! and a finding off its form kept in no form instead of read as the
//! finding it states, read with its slip unlisted, or left out of the
//! summary's count; a generalist's blocking finding lost to a nit it
//! stated later at its place (ENG-41); and a specialist that stated a
//! line that does not read and names no file and line left off the list
//! of what the review did not review (ENG-38).

use super::*;

/// What every case runs: the ENG-39 and ENG-40 check of how the review
/// reads each run's log, through `review-run` and the gate.
fn check() -> Check {
    cargo_lib_test(
        "engineering",
        "review_logs::tests::the_checkout_s_review_run_reads_every_log_whatever_its_run_ended_with",
    )
}

pub(super) fn review_log_cases() -> Vec<Case> {
    const RUN: &str = "tooling/review-run/src/run.rs";
    const OUTCOME: &str = "tooling/review-run/src/outcome.rs";
    let mut cases = vec![
        case(
            "a run cut off after a model call read as one that did not run",
            "ENG-39",
            Injection::replace(
                RUN,
                "    if log.ran() { (None, why)",
                "    if log.ran() && why.is_none() { (None, why)",
            ),
            check(),
            "cut: a specialist cut off after reading its whole diff is not consulted",
        ),
        case(
            "review-run no longer deciding from a specialist's reads what it read",
            "ENG-40",
            Injection::replace(
                RUN,
                "reading::uncovered(workdir, &unit.stem(), log)",
                "reading::uncovered(workdir, &unit.stem(), log).filter(|_| false)",
            ),
            check(),
            "partial: the lines a specialist did not read are not its gap",
        ),
        case(
            "the lines set aside as no finding left out of review/ignored.json",
            "ENG-40",
            Injection::replace(
                OUTCOME,
                "        .flat_map(|run| run.ignored.iter().cloned())\n",
                "        .flat_map(|run| run.ignored.iter().cloned().filter(|_| false))\n",
            ),
            check(),
            "all-well: a line saying all is well is not listed in review/ignored.json",
        ),
        case(
            "a finding-shaped line that does not read and names no file and line dropped unseen",
            "ENG-40",
            Injection::replace(
                OUTCOME,
                "        for line in run.unreadable.iter().take(MOST_UNREADABLE) {\n",
                "        for line in run.unreadable.iter().take(MOST_UNREADABLE).filter(|_| false) {\n",
            ),
            check(),
            "malformed: a line naming no file and line is not its own blocking finding quoting it",
        ),
        case(
            "a line that does not read discarding the findings beside it",
            "ENG-40",
            Injection::replace(
                "tooling/review-run/src/reading.rs",
                "    let report = with_outcome(&split.clean, ending);\n",
                "    let report = with_outcome(\n        if split.unreadable.is_empty() { &split.clean } else { \"\" },\n        ending,\n    );\n",
            ),
            check(),
            "malformed: the finding beside a line naming no file and line is not kept",
        ),
        case(
            "a specialist whose log holds no model call consulted as one that ran",
            "ENG-39",
            Injection::replace(
                RUN,
                "    if log.ran() { (None, why)",
                "    if log.ran() || log.subtype != \"none\" { (None, why)",
            ),
            check(),
            "silent: a specialist whose log holds no model call is consulted",
        ),
    ];
    cases.extend(cut_before_stating_cases());
    cases.push(part_case());
    cases.push(unread_case());
    cases.push(early_line_case());
    cases.extend(error_cases());
    cases
}

/// A run that ended on an error, a usage limit or a call the model's
/// API refused, read with the harness's text as its answer (ENG-40), or
/// a generalist so ended reported silent with no word of why (ENG-39):
/// the author is sent looking for a turn budget the run never reached.
fn error_cases() -> [Case; 2] {
    [
        case(
            "a run's error read as the agent's answer",
            "ENG-40",
            Injection::replace(
                "tooling/review-eval/src/log.rs",
                "                log.error = std::mem::take(&mut log.answer);\n",
                "                log.error = log.answer.clone();\n",
            ),
            cargo_lib_test(
                "review-eval",
                "log::tests::a_result_that_is_an_error_names_the_harness_s_refusal",
            ),
            "a_result_that_is_an_error_names_the_harness_s_refusal",
        ),
        case(
            "a generalist that ended on an error reported silent with no word of why",
            "ENG-39",
            Injection::replace(
                "tooling/review-run/src/outcome/errors.rs",
                "        if let (Some(finding), false) = (finding, error.is_empty()) {\n",
                "        if let (Some(finding), true) = (finding, error.is_empty()) {\n",
            ),
            cargo_lib_test(
                "review-run",
                "outcome::errors::tests::the_error_a_run_ended_on_is_added_on_one_line_to_the_finding_on_its_silence",
            ),
            "the_error_a_run_ended_on_is_added_on_one_line_to_the_finding_on_its_silence",
        ),
    ]
}

/// A generalist's weighing line its final answer leaves out no longer
/// counted by the grader: its instructions ask for the whole weighing
/// in the final answer, and the slip is how an evaluation run shows a
/// line stated before it.
fn early_line_case() -> Case {
    case(
        "the grader not counting a generalist's line its final answer leaves out",
        "ENG-32",
        Injection::replace(
            "tooling/review-eval/src/grade/early.rs",
            "        if strict(line) && !held && !early.contains(&line) {\n",
            "        if strict(line) && !held && early.contains(&line) {\n",
        ),
        cargo_lib_test(
            "review-eval",
            "grade::early::tests::a_weighing_line_the_final_answer_does_not_hold_is_a_slip",
        ),
        "a_weighing_line_the_final_answer_does_not_hold_is_a_slip",
    )
}

/// A run cut off before it stated any line or an outcome taken for a
/// clean pass, by the review and by the grader.
fn cut_before_stating_cases() -> Vec<Case> {
    vec![
        case(
            "a specialist cut off before it stated anything taken for a clean pass",
            "ENG-39",
            Injection::replace(
                "tooling/review-run/src/reading.rs",
                "    let stated_nothing = cut && states_nothing(texts, answer);\n",
                "    let stated_nothing = cut && states_nothing(texts, answer) && texts.is_empty();\n",
            ),
            check(),
            "cut-silent: a specialist cut off before it stated anything is not named partial",
        ),
        case(
            "the grader passing a run cut off before it stated anything",
            "ENG-32",
            Injection::replace(
                "tooling/review-eval/src/grade.rs",
                "    if !log.succeeded() && states_nothing(&log.texts, &log.answer) {\n",
                "    if !log.succeeded() && states_nothing(&log.texts, &log.answer) && log.texts.is_empty() {\n",
            ),
            cargo_lib_test(
                "review-eval",
                "grade::tests::a_specialist_cut_off_before_it_stated_anything_fails_even_a_case_that_expects_none",
            ),
            "a_specialist_cut_off_before_it_stated_anything_fails_even_a_case_that_expects_none",
        ),
    ]
}

/// A part that did not run left out of the review the ENG-39 parts
/// check runs end to end.
fn part_case() -> Case {
    case(
        "a part that did not run left out of the review the ENG-39 parts check runs",
        "ENG-39",
        Injection::replace(
            "tooling/review-run/src/parts.rs",
            "if let Some(why) = &run.failure {",
            "if let Some(why) = run.failure.as_ref().filter(|_| false) {",
        ),
        cargo_lib_test(
            "review-run",
            "parts::tests::a_failed_part_makes_the_merged_run_incomplete_naming_it_and_keeps_every_part_s_findings",
        ),
        "a_failed_part_makes_the_merged_run_incomplete_naming_it_and_keeps_every_part_s_findings",
    )
}

/// A specialist that stated its report and only left lines of its diff
/// unread counted toward the mass failure, so the generalists never
/// weigh what it found.
fn unread_case() -> Case {
    case(
        "review-run counting a specialist that only left its diff unread toward the mass failure",
        "ENG-38",
        Injection::replace(
            "tooling/review-run/src/tasks.rs",
            "    !run.answered() || !run.stated_nothing.is_empty() || !run.unreadable.is_empty()\n",
            "    !run.whole()\n",
        ),
        cargo_lib_test(
            "engineering",
            "review_controls::tests::the_checkout_s_review_run_holds_its_agents_to_the_controls",
        ),
        "review-code did not start though no specialist's run failed",
    )
}

/// A finding off its form no longer read as the finding it states, its
/// slip no longer listed, or no longer counted in the review's summary;
/// and a blocking finding a later nit at its place replaces.
pub(super) fn review_reading_cases() -> Vec<Case> {
    const REPORT: &str = "tooling/review-gate/src/report.rs";
    vec![
        case(
            "a finding line off its form kept in no form, not read as the finding it states",
            "ENG-40",
            Injection::replace(
                REPORT,
                "            .or_else(|| near.then(|| near::linked(said, rest)).flatten())\n",
                "",
            ),
            check(),
            "off-form: a finding off its form is not kept as the finding it states",
        ),
        case(
            "a finding read off its form with its slip left unlisted",
            "ENG-40",
            Injection::replace(
                REPORT,
                "    if off_form(text) {\n",
                "    if off_form(text) && text.is_empty() {\n",
            ),
            check(),
            "off-form: a finding read off its form is not listed in review/ignored.json",
        ),
        case(
            "a finding read off its form left out of the summary's count",
            "ENG-40",
            Injection::replace(
                "tooling/review-run/src/reading.rs",
                "            off_form,\n",
                "            0,\n",
            ),
            check(),
            "off-form: a finding read off its form is not counted in the review's summary",
        ),
        case(
            "a generalist's blocking finding lost to a nit stated later at its place",
            "ENG-41",
            Injection::replace(
                "tooling/review-eval/src/report.rs",
                " || (nit && severity_is(l, BLOCKING)));\n",
                " || (nit && l.is_empty()));\n",
            ),
            cargo_lib_test(
                "engineering",
                "review_weighings::tests::the_checkout_s_review_run_reads_a_whole_weighing_and_decides_a_partial_one",
            ),
            "the blocking finding review-code stated at src/a.rs:1 is lost to its later nit",
        ),
    ]
}

/// The drift the list of what the review did not review exists to
/// catch (ENG-38): a specialist that stated a line that does not read
/// and names no file and line left off the list, so the review blocks
/// on the line but a review resumed from the list never runs that
/// specialist again.
pub(super) fn review_listed_cases() -> Vec<Case> {
    vec![case(
        "a specialist that stated a line naming no file and line left off the list of what was not reviewed",
        "ENG-38",
        Injection::replace(
            "tooling/review-run/src/outcome.rs",
            "            unreadable.push(Gap::new(&run.name, line.part, gaps::unreadable(line)));\n",
            "            let _ = gaps::unreadable(line);\n",
        ),
        cargo_lib_test(
            "engineering",
            "review_logs::tests::the_checkout_s_review_run_lists_what_it_did_not_review",
        ),
        "malformed: a specialist that stated a line that does not read is not listed beside the review outcome, quoting it",
    )]
}

/// The drift the deadline mode of the log check exists to catch
/// (ENG-39, I6): a run killed at its deadline, whose log ends with no
/// result to report its cost, read as one that did not run though its
/// model calls used tokens, so it is paid for twice and what it found
/// is lost.
pub(super) fn review_deadline_cases() -> Vec<Case> {
    vec![case(
        "a run killed at its deadline after its model calls read as one that did not run",
        "ENG-39",
        Injection::replace(
            "tooling/review-eval/src/log.rs",
            ".filter(|u| u.fresh + u.cache_write + u.cache_read + u.output > 0)",
            ".filter(|_| false)",
        ),
        check(),
        "deadline: a specialist cut off after reading its whole diff is not consulted",
    )]
}
