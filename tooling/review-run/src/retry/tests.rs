use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use review_eval::host::{Command, Output};
use testkit::TempDir;

use super::*;
use crate::fake::{self, FakeHost, agent_of, prompt_of};
use crate::plan::{Plan, parse_dispatch};
use crate::run::Options;

/// The ids a report may cite: the invariants and ENG-28.
fn known() -> BTreeSet<String> {
    let mut known = review_gate::report::invariants();
    known.insert("ENG-28".to_owned());
    known
}

#[test]
fn a_report_the_gate_takes_is_no_refusal() {
    let report = "a.rs:1 — if not addressed: x — I2\noutcome: findings — one.\n";

    assert_eq!(refusal(report, "outcome: findings — one.", &known()), None);
}

#[test]
fn a_refused_line_is_quoted_beside_the_gate_s_problem() {
    let report = "a.rs:1 — if not addressed: x — I2\n\
                  revised: `a.rs:1 — old` → `a.rs:1 — new`\n\
                  outcome: findings — one.\n";

    assert_eq!(
        refusal(report, "outcome: findings — one.", &known()).as_deref(),
        Some(
            "has a report whose line 2 is neither a linked finding nor a requirement request: \
             `revised: `a.rs:1 — old` → `a.rs:1 — new``"
        )
    );
}

#[test]
fn an_unknown_id_and_a_template_place_quote_their_line_too() {
    let cited = "a.rs:1 — if not addressed: x — ENG-999\noutcome: findings — one.\n";
    let refused = refusal(cited, "outcome: findings — one.", &known()).unwrap();
    assert!(
        refused.ends_with(
            "cites ENG-999, which no requirement or invariant has: \
             `a.rs:1 — if not addressed: x — ENG-999`"
        ),
        "{refused}"
    );

    let template = "path:line — if not addressed: x — I2\noutcome: findings — one.\n";
    let refused = refusal(template, "outcome: findings — one.", &known()).unwrap();
    assert!(
        refused.ends_with(": `path:line — if not addressed: x — I2`"),
        "{refused}"
    );
}

#[test]
fn a_line_saying_all_is_well_quotes_its_line_and_says_to_leave_it_out() {
    let report = "a.rs:1 — if not addressed: the range matches — as checked.\n\
                  outcome: none — clean.\n";

    assert_eq!(
        refusal(report, "outcome: none — clean.", &known()).as_deref(),
        Some(
            "has a report whose line 1 cites no requirement or invariant id: a line saying all \
             is well is not a finding, so leave it out: \
             `a.rs:1 — if not addressed: the range matches — as checked.`"
        )
    );
}

#[test]
fn a_line_ending_with_no_finding_is_a_note_and_no_refusal() {
    let report = "note: all is well, not a finding: a.rs:1 — if not addressed: x — no finding.\n\
                  outcome: none — clean.\n";

    assert_eq!(refusal(report, "outcome: none — clean.", &known()), None);
}

#[test]
fn a_missing_dash_quotes_its_line_and_a_remark_after_the_ids_is_taken() {
    let report = "a.rs:1: if not addressed: x — I2\noutcome: findings — one.\n";
    let want = "names a place with no spaced dash after it: write `path:line — if not addressed: \
                …` or `path:line — request: …`, the dash between spaces: `a.rs:1: if not \
                addressed: x — I2`";

    let refused = refusal(report, "outcome: findings — one.", &known()).unwrap();

    assert!(refused.ends_with(want), "{refused}");
    let near = "a.rs:1 — if not addressed: x — I2 (provisional)\noutcome: findings — one.\n";
    assert_eq!(refusal(near, "outcome: findings — one.", &known()), None);
}

#[test]
fn a_problem_of_no_line_is_the_gate_s_problem_alone() {
    let cases = [
        ("outcome: findings — one.\n", "outcome: findings — one."),
        (
            "a.rs:1 — if not addressed: x — I2\noutcome: none — clean.\n",
            "outcome: none — clean.",
        ),
        ("", ""),
        (
            "a.rs:1 — if not addressed: x — I2\noutcome: findings — one.\n",
            "outcome: none — clean.",
        ),
    ];
    let want = [
        "has a report whose outcome is findings but which holds none",
        "has a report whose outcome is none but which holds findings",
        "has an empty report",
        "answered another outcome in the run log than its report ends with",
    ];
    for ((report, answer), want) in cases.into_iter().zip(want) {
        assert_eq!(refusal(report, answer, &known()).as_deref(), Some(want));
    }
}

#[test]
fn a_run_that_did_not_run_is_told_why_and_to_state_as_it_goes() {
    let note = note("its run ended with error_max_turns");

    assert!(
        note.starts_with(
            "Your previous attempt did not run: its run ended with error_max_turns. \
             This attempt is judged alone: state each finding line the moment you have checked \
             it, read each file once, search no whole tree, and send your outcome line \
             before your turns or time run out. "
        ),
        "{note}"
    );
    assert!(note.ends_with(FORMS), "{note}");
}

#[test]
fn the_forms_are_two_lines_each_with_a_real_place() {
    assert_eq!(FORMS.lines().count(), 2);
    assert!(FORMS.contains("`revised: <one full finding line>`"));
    assert!(FORMS.contains("`withdrawn: docs/x.md:12 — <reason>`"));
    assert!(FORMS.contains("A line is only for a problem: what is sound gets none"));
    assert!(FORMS.contains("`outcome: findings — <sentence>`"));
    assert!(!FORMS.contains(review_gate::report::TEMPLATE_PLACE));
}

/// A work directory defining lang-rust and review-code, lang-rust's
/// diff split in two parts at [`SPLIT`] when `split` holds.
fn workdir(split: bool) -> TempDir {
    let dir = TempDir::new().unwrap();
    fake::define(dir.path(), "lang-rust", 20);
    fake::define(dir.path(), "review-code", 40);
    if split {
        let diffs = dir.path().join("review/diffs");
        fs::create_dir_all(&diffs).unwrap();
        let section = |path: &str| format!("diff --git a/{path} b/{path}\n{}\n", "+".repeat(60));
        fs::write(
            diffs.join("lang-rust.diff"),
            section("a.rs") + &section("b.rs"),
        )
        .unwrap();
    }
    dir
}

const SPLIT: usize = 100;

/// Reviews lang-rust under review-code with `claude` answering as
/// `script`: the runs, the progress lines and the host.
fn review_of(
    dir: &Path,
    script: impl Fn(&Command) -> Result<Output, String> + Sync + 'static,
) -> (Vec<AgentRun>, Vec<String>, FakeHost) {
    let host = FakeHost::new(script);
    let lines = Mutex::new(Vec::new());
    let plan = Plan {
        class: "standard".to_owned(),
        touched: 1,
        dispatch: parse_dispatch(r#"{"review-code": ["lang-rust"]}"#).unwrap(),
    };
    let options = Options {
        split: SPLIT,
        ..Options::default()
    };
    let runs = crate::run::review(&host, dir, &plan, &known(), options, None, &|l| {
        lines.lock().unwrap().push(l.to_owned());
    })
    .unwrap();
    (runs, lines.into_inner().unwrap(), host)
}

/// A finding line at the forms' template place, as a specialist
/// copied one: it names no place, so it does not read.
const MALFORMED: &str = "path:line — if not addressed: a copied form — I9";

/// A specialist that, before it is told why its first did not run,
/// states a finding and [`MALFORMED`]; told, states nothing and answers
/// none.
fn malformed_once(c: &Command) -> Result<Output, String> {
    let prompt = prompt_of(c);
    if !prompt.contains("a specialist") {
        return fake::generalist(c);
    }
    if prompt.contains("previous attempt") {
        return fake::answer(c, &[], "outcome: none — clean.");
    }
    let outcome = "outcome: findings — one.";
    fake::answer(c, &[fake::FINDING, MALFORMED, outcome], outcome)
}

/// The prompts lang-rust's runs had, in the order they started.
fn specialist_prompts(host: &FakeHost) -> Vec<String> {
    let calls = host.calls.lock().unwrap();
    calls
        .iter()
        .filter(|c| agent_of(c) == "lang-rust")
        .map(prompt_of)
        .collect()
}

#[test]
fn a_line_naming_no_place_is_named_apart_and_its_run_is_not_paid_for_again() {
    let dir = workdir(false);

    let (runs, _, host) = review_of(dir.path(), malformed_once);

    let rust = &runs[0];
    assert!(rust.answered(), "{:?}", rust.failure);
    assert_eq!(rust.attempts, 1);
    assert_eq!(specialist_prompts(&host).len(), 1);
    assert!((rust.log.cost - 0.01).abs() < 1e-9, "{}", rust.log.cost);
    // Its finding is its report, which the gate takes; the line naming
    // no place is named apart.
    let report = fs::read_to_string(dir.path().join("review/reports/lang-rust.md")).unwrap();
    assert_eq!(
        report,
        format!("{}\noutcome: findings — one.\n", fake::FINDING)
    );
    assert_eq!(refusal(&report, &rust.log.answer, &known()), None);
    assert_eq!(
        rust.unreadable
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>(),
        [MALFORMED]
    );
    assert!(
        !dir.path()
            .join("review/logs/lang-rust.first.jsonl")
            .exists()
    );
}

#[test]
fn a_run_cut_off_after_it_cost_money_keeps_what_it_stated_and_is_not_run_again() {
    let dir = workdir(false);

    let (runs, lines, host) = review_of(dir.path(), |c| {
        if !prompt_of(c).contains("a specialist") {
            return fake::generalist(c);
        }
        fake::write_log(
            c,
            &fake::log_of(&[fake::FINDING], "error_max_turns", "", 0.1),
        );
        Ok(Output::default())
    });

    let rust = &runs[0];
    assert_eq!(rust.failure, None);
    assert_eq!(
        rust.cut.as_deref(),
        Some("its run ended with error_max_turns")
    );
    assert_eq!(rust.attempts, 1);
    assert_eq!(specialist_prompts(&host).len(), 1);
    assert!(
        lines
            .iter()
            .any(|l| l
                .ends_with("not run again: it cost 0.1000 USD, so its log is read as it stands")),
        "{lines:?}"
    );
    // What it stated is its report, its outcome derived from its lines.
    assert_eq!(
        fs::read_to_string(dir.path().join("review/reports/lang-rust.md")).unwrap(),
        format!(
            "{}\noutcome: findings — 1 finding stated in the run log\n",
            fake::FINDING
        )
    );
}

#[test]
fn a_run_that_cost_nothing_and_did_not_answer_is_run_once_more_told_why() {
    let dir = workdir(false);

    let (runs, lines, host) = review_of(dir.path(), |c| {
        if !prompt_of(c).contains("a specialist") {
            return fake::generalist(c);
        }
        if prompt_of(c).contains("previous attempt") {
            return fake::specialist(c);
        }
        Err("claude did not start".to_owned())
    });

    let rust = &runs[0];
    assert!(rust.answered(), "{:?}", rust.failure);
    assert_eq!(rust.attempts, 2);
    assert!(
        specialist_prompts(&host)[1].ends_with(&note("claude did not start")),
        "{lines:?}"
    );
}

#[test]
fn a_report_that_cannot_be_written_fails_the_run_saying_so() {
    let dir = workdir(false);
    // A directory where the report goes, so the write fails.
    fs::create_dir_all(dir.path().join("review/reports/lang-rust.md")).unwrap();

    let (runs, _, _) = review_of(dir.path(), |c| {
        if !prompt_of(c).contains("a specialist") {
            return fake::generalist(c);
        }
        fake::write_log(
            c,
            &fake::log_of(&[fake::FINDING], "error_max_turns", "", 0.1),
        );
        Ok(Output::default())
    });

    let failure = runs[0].failure.clone().unwrap();
    assert!(
        failure.starts_with("its report could not be written: "),
        "{failure}"
    );
}

#[test]
fn a_part_s_line_in_no_form_is_named_by_its_part_and_the_merge_keeps_the_rest() {
    let dir = workdir(true);

    let (runs, _, host) = review_of(dir.path(), |c| {
        if prompt_of(c).contains("you are part 2 of 2") {
            malformed_once(c)
        } else {
            fake::specialist(c)
        }
    });

    assert_eq!(specialist_prompts(&host).len(), 2);
    let rust = &runs[0];
    assert_eq!((rust.parts, rust.attempts), (2, 2));
    let report = fs::read_to_string(dir.path().join("review/reports/lang-rust.md")).unwrap();
    assert!(
        report.contains(fake::FINDING) && !report.contains(MALFORMED),
        "{report}"
    );
    assert_eq!(refusal(&report, &rust.log.answer, &known()), None);
    assert_eq!(rust.unreadable.len(), 1);
    assert_eq!(rust.unreadable[0].part, Some(2));
    assert!(rust.partial.is_empty(), "{:?}", rust.partial);
}

/// One model call that used tokens, and no result: a run killed at its
/// deadline or crashed after the model was called.
const CALLED: &str = r#"{"type":"assistant","parent_tool_use_id":null,"message":{"id":"m1","model":"claude-haiku-5-5","usage":{"input_tokens":10,"output_tokens":5},"content":[{"type":"text","text":"src/a.rs:3 — if not addressed: a long line hides a bug — I9"}]}}"#;

/// A result that failed before any model call: no cost, one turn
/// counted, no usage.
const FREE: &str = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"","total_cost_usd":0,"num_turns":1}"#;

#[test]
fn a_run_with_model_calls_and_no_result_is_charged_and_not_run_again() {
    let dir = workdir(false);

    let (runs, lines, host) = review_of(dir.path(), |c| {
        if !prompt_of(c).contains("a specialist") {
            return fake::generalist(c);
        }
        fake::write_log(c, &format!("{CALLED}\n"));
        Ok(Output {
            timed_out: true,
            ..Output::default()
        })
    });

    let rust = &runs[0];
    assert_eq!(rust.failure, None);
    assert_eq!(rust.cut.as_deref(), Some("its run ended with deadline"));
    assert_eq!(rust.attempts, 1);
    assert_eq!(specialist_prompts(&host).len(), 1);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("not run again: it made 1 model call")),
        "{lines:?}"
    );
}

#[test]
fn a_failure_that_cost_nothing_runs_once_more_whatever_turns_it_counts() {
    let dir = workdir(false);

    let (runs, _, host) = review_of(dir.path(), |c| {
        if !prompt_of(c).contains("a specialist") {
            return fake::generalist(c);
        }
        if prompt_of(c).contains("previous attempt") {
            return fake::specialist(c);
        }
        fake::write_log(c, &format!("{FREE}\n"));
        Ok(Output::default())
    });

    assert!(runs[0].answered(), "{:?}", runs[0].failure);
    assert_eq!(runs[0].attempts, 2);
    assert_eq!(specialist_prompts(&host).len(), 2);
}

#[test]
fn a_run_is_billed_its_cost_or_its_tier_s_cap_when_charged_with_none_reported() {
    let parse = review_eval::log::parse;

    assert!((billed(&parse(CALLED), 0.3) - 0.3).abs() < 1e-9);
    assert!((billed(&parse(&fake::log("x", 0.25)), 0.3) - 0.25).abs() < 1e-9);
    assert!(billed(&parse(FREE), 0.3).abs() < 1e-9);
}

#[test]
fn a_run_that_answered_with_no_cost_reported_is_billed_nothing_whatever_its_tokens() {
    let parse = review_eval::log::parse;
    let result = r#"{"type":"result","subtype":"success","is_error":false,"result":"outcome: none — clean.","total_cost_usd":0,"num_turns":1}"#;
    let answered = parse(&format!("{CALLED}\n{result}"));
    assert!(answered.charged().is_some(), "its model calls used tokens");

    assert!(billed(&answered, 0.3).abs() < 1e-9);
    let unpriced = parse(&format!(
        "{CALLED}\n{}",
        result.replace(",\"total_cost_usd\":0", "")
    ));
    assert!(billed(&unpriced, 0.3).abs() < 1e-9, "no cost in its result");
    let failed = parse(&format!(
        "{CALLED}\n{}",
        result.replace("\"success\"", "\"error_max_turns\"")
    ));
    assert!(
        billed(&failed, 0.3).abs() < 1e-9,
        "a result, though no success"
    );
}

#[test]
fn a_run_killed_after_model_calls_is_charged_its_tier_s_cap_and_kept_as_spent() {
    let dir = workdir(false);

    let (runs, _, _) = review_of(dir.path(), |c| {
        if !prompt_of(c).contains("a specialist") {
            return fake::generalist(c);
        }
        fake::write_log(c, &format!("{CALLED}\n"));
        Ok(Output {
            timed_out: true,
            ..Output::default()
        })
    });

    let cap = review_eval::runner::SPECIALIST_BUDGET_USD;
    assert!((runs[0].charged - cap).abs() < 1e-9, "{}", runs[0].charged);
    assert!(runs[0].log.cost.abs() < 1e-9, "its log reports no cost");
    let spend = fs::read_to_string(dir.path().join(crate::spend::SPEND)).unwrap();
    let spent = crate::spend::check(&spend).unwrap();
    assert!((spent - cap - runs[1].charged).abs() < 1e-9, "{spend}");
}

#[test]
fn a_run_that_panics_releases_its_reservation_so_a_waiting_run_starts() {
    let dir = workdir(false);
    let host = FakeHost::new(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        panic!("the run broke");
    });
    let plan = Plan {
        class: "standard".to_owned(),
        touched: 1,
        dispatch: parse_dispatch(r#"{"review-code": ["lang-rust"]}"#).unwrap(),
    };
    let known = known();
    let r = Review {
        host: &host,
        clock: &crate::fake::FakeClock::default(),
        workdir: dir.path(),
        plan: &plan,
        known: &known,
        options: Options::default(),
        resume: None,
        keys: None,
        store: None,
        scrubber: None,
        sessions: None,
        progress: &|_| {},
    };
    let most = review_eval::runner::SPECIALIST_BUDGET_USD;
    let c = Controls {
        budget: crate::controls::Budget::new(most * 1.5, 0.0),
        breaker: crate::controls::Breaker::new(crate::controls::Fraction::WHOLE, 1),
        live: crate::live::Live::default(),
    };
    let unit = Unit::whole("lang-rust".to_owned());

    let waited = std::thread::scope(|scope| {
        let broken = scope.spawn(|| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tried(&r, &c, &unit, None)))
                .is_err()
        });
        while c.budget.fits(most) {
            std::thread::yield_now();
        }
        // Its cap does not fit beside the one the broken run holds.
        let waiting = c
            .budget
            .reserve(most, std::time::Duration::from_secs(5))
            .map(drop);
        assert!(broken.join().unwrap(), "the run panicked");
        waiting
    });

    assert_eq!(waited, Ok(()), "the broken run's cap was released");
    assert!(c.budget.fits(most * 1.5), "nothing is held");
}

#[test]
fn a_second_attempt_cut_off_after_it_cost_money_is_told_and_not_run_a_third_time() {
    let dir = workdir(false);
    let tries = Mutex::new(0);

    let (runs, lines, host) = review_of(dir.path(), move |c| {
        if !prompt_of(c).contains("a specialist") {
            return fake::generalist(c);
        }
        let mut n = tries.lock().unwrap();
        *n += 1;
        let log = if *n == 1 {
            format!("{FREE}\n")
        } else {
            fake::log_of(&[fake::FINDING], "error_max_turns", "", 0.1)
        };
        fake::write_log(c, &log);
        Ok(Output::default())
    });

    let rust = &runs[0];
    assert_eq!(rust.failure, None);
    assert_eq!(rust.attempts, 2);
    assert_eq!(specialist_prompts(&host).len(), 2);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("not run again: it cost 0.1000 USD")),
        "{lines:?}"
    );
}

#[test]
fn a_second_attempt_a_cost_cap_stopped_is_told_why_it_never_runs_again() {
    let dir = workdir(false);
    let tries = Mutex::new(0);

    let (runs, lines, _) = review_of(dir.path(), move |c| {
        if !prompt_of(c).contains("a specialist") {
            return fake::generalist(c);
        }
        let mut n = tries.lock().unwrap();
        *n += 1;
        let log = if *n == 1 {
            format!("{FREE}\n")
        } else {
            fake::log_of(&[fake::FINDING], "error_max_budget_usd", "", 0.2)
        };
        fake::write_log(c, &log);
        Ok(Output::default())
    });

    assert_eq!(runs[0].attempts, 2);
    assert!(
        lines
            .iter()
            .any(|l| l
                .contains("not run again: a cost cap stopped it, and another run would cost more")),
        "{lines:?}"
    );
}
