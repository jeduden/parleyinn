use std::collections::BTreeSet;
use std::fs;
use std::sync::Mutex;

use review_eval::host::{Command, Output};
use review_eval::runner::usd;
use testkit::TempDir;

use super::*;
use crate::fake::{self, FakeHost, agent_of, log, prompt_of, write_log};
use crate::plan::{Plan, parse_dispatch};
use crate::run::{Options, review};

/// A weighing of another place than [`fake::FINDING`]'s, src/a.rs:3.
const ELSEWHERE: &str = "src/b.rs:9 — blocking — a panic — lang-rust\nDone.";
/// The line that weighs the place [`ELSEWHERE`] skips.
const THERE: &str = "src/a.rs:3 — nit — a long line — lang-rust";

/// Whether `command` is the question on the places skipped.
fn asked(command: &Command) -> bool {
    let log = command.stdout_to.as_ref().unwrap();
    log.to_string_lossy().ends_with(".skipped.jsonl")
}

/// Runs one specialist and its generalist, which answers `first` at
/// `cost` US dollars and then what `again` does when asked; returns the
/// generalist's run, the commands it was run by, what was told and the
/// work directory.
fn reviewed(
    first: &'static str,
    cost: f64,
    again: impl Fn(&Command) -> Result<Output, String> + Sync + 'static,
) -> (AgentRun, Vec<Command>, String, TempDir) {
    let dir = TempDir::new().unwrap();
    fake::define(dir.path(), "lang-rust", 20);
    fake::define(dir.path(), "review-code", 40);
    let host = FakeHost::new(move |c| {
        if agent_of(c) == "lang-rust" {
            fake::specialist(c)
        } else if asked(c) {
            again(c)
        } else {
            write_log(c, &log(first, cost));
            Ok(Output::default())
        }
    });
    let plan = Plan {
        class: "standard".to_owned(),
        touched: 1,
        dispatch: parse_dispatch(r#"{"review-code": ["lang-rust"]}"#).unwrap(),
    };
    let known: BTreeSet<String> = review_gate::report::invariants();
    let told = Mutex::new(String::new());
    let runs = review(
        &host,
        dir.path(),
        &plan,
        &known,
        Options::default(),
        None,
        &|line| {
            let mut told = told.lock().unwrap();
            told.push_str(line);
            told.push('\n');
        },
    )
    .unwrap();
    let run = runs.into_iter().find(|r| r.name == "review-code").unwrap();
    let calls = host.calls.lock().unwrap();
    let calls = (calls.iter())
        .filter(|c| agent_of(c) == "review-code")
        .cloned()
        .collect();

    (run, calls, told.into_inner().unwrap(), dir)
}

/// Answers the question with `text`, at two cents.
fn with(text: &'static str) -> impl Fn(&Command) -> Result<Output, String> + Sync {
    move |c| {
        write_log(c, &log(text, 0.02));
        Ok(Output::default())
    }
}

#[test]
fn a_skipped_place_is_weighed_in_the_same_review_and_paid_from_its_budget() {
    let (run, calls, told, dir) = reviewed(ELSEWHERE, 0.10, with(THERE));

    assert_eq!(calls.len(), 2);
    assert_eq!(run.log.answer, format!("{ELSEWHERE}\n{THERE}"));
    assert_eq!(run.weighed_late, 1);
    assert!((run.charged - 0.12).abs() < 1e-9, "{}", run.charged);
    let spent = fs::read_to_string(dir.path().join(crate::spend::SPEND)).unwrap();
    let spent = crate::spend::check(&spent).unwrap();
    assert!((spent - 0.13).abs() < 1e-9, "{spent}");
    assert!(
        told.contains(
            "review-code: asked once more to weigh 1 place it skipped, 1 line taken, 0 still \
             skipped"
        ),
        "{told}"
    );
}

#[test]
fn the_question_names_the_place_and_holds_its_own_cap() {
    let (_, calls, _, _) = reviewed(ELSEWHERE, 0.10, with(THERE));

    let question = &calls[1];
    assert!(prompt_of(question).contains("\n\n- `src/a.rs:3`\n\n"));
    let at = question.args.iter().position(|a| a == "--max-budget-usd");
    assert_eq!(
        question.args[at.unwrap() + 1],
        usd(runner::SKIPPED_BUDGET_USD)
    );
}

#[test]
fn a_place_skipped_again_is_asked_for_no_third_time() {
    let (run, calls, told, _) = reviewed(ELSEWHERE, 0.10, with("None."));

    assert_eq!(calls.len(), 2);
    assert_eq!((run.log.answer.as_str(), run.weighed_late), (ELSEWHERE, 0));
    assert!((run.charged - 0.12).abs() < 1e-9, "{}", run.charged);
    assert!(told.contains("0 lines taken, 1 still skipped"), "{told}");
}

#[test]
fn a_whole_weighing_and_one_that_says_nothing_are_asked_nothing() {
    for first in [THERE, "I looked at it."] {
        let (run, calls, _, _) = reviewed(first, 0.10, with(THERE));

        assert_eq!((calls.len(), run.weighed_late), (1, 0), "{first}");
    }
}

#[test]
fn a_question_that_does_not_fit_fails_or_is_cut_off_changes_nothing_and_is_told() {
    let (run, calls, told, _) = reviewed(ELSEWHERE, 4.50, with(THERE));
    assert_eq!((calls.len(), run.log.answer.as_str()), (1, ELSEWHERE));
    assert!(
        told.contains(
            "it weighed no finding at src/a.rs:3, and asking once more gave nothing: over budget:"
        ),
        "{told}"
    );

    let (run, _, told, _) = reviewed(ELSEWHERE, 0.10, |_| Err("no claude".to_owned()));
    assert_eq!(run.log.answer, ELSEWHERE);
    assert!(told.contains("gave nothing: no claude"), "{told}");

    let (run, _, told, _) = reviewed(ELSEWHERE, 0.10, |c| {
        write_log(c, &fake::log_of(&[THERE], "error_max_turns", "", 0.02));
        Ok(Output::default())
    });
    assert_eq!(run.log.answer, ELSEWHERE);
    assert!((run.charged - 0.12).abs() < 1e-9, "{}", run.charged);
    assert!(
        told.contains("its run ended with error_max_turns"),
        "{told}"
    );
}

#[test]
fn a_generalist_cut_off_or_not_run_and_a_specialist_are_asked_nothing() {
    let dir = TempDir::new().unwrap();
    let host = FakeHost::new(with(THERE));
    let plan = Plan {
        class: "standard".to_owned(),
        touched: 1,
        dispatch: parse_dispatch(r#"{"review-code": ["lang-rust"]}"#).unwrap(),
    };
    let r = Review {
        host: &host,
        clock: &fake::FakeClock::default(),
        workdir: dir.path(),
        plan: &plan,
        known: &BTreeSet::new(),
        options: Options::default(),
        resume: None,
        keys: None,
        store: None,
        scrubber: None,
        progress: &|_| {},
    };
    let c = Controls {
        budget: crate::controls::Budget::new(5.0, 0.0),
        breaker: crate::controls::Breaker::new(crate::controls::BREAKER_FRACTION, 1),
        live: crate::live::Live::default(),
    };
    let run = |name: &str, failure: Option<&str>, cut: Option<&str>| {
        let unit = Unit::whole(name.to_owned());
        let mut run = AgentRun::of(
            unit.name.clone(),
            unit.kind,
            failure.map(str::to_owned),
            review_eval::log::RunLog::default(),
            1,
        );
        run.cut = cut.map(str::to_owned);
        run.log.texts = vec![ELSEWHERE.to_owned()];
        (unit, run)
    };

    for (unit, run) in [
        run("review-code", None, Some("cut")),
        run("review-code", Some("no call"), None),
        run("lang-rust", None, None),
    ] {
        let asked = ask(&r, &c, &unit, run.clone(), &[fake::FINDING]);
        assert_eq!(asked, run);
    }
    assert!(host.agents().is_empty());
}

#[test]
fn a_line_is_added_only_where_it_weighs_a_skipped_place_and_replaces_none() {
    let reports = [
        "src/a.rs:3 — if not addressed: a long line hides a bug — I9\n\
         src/b.rs:9 — if not addressed: a panic — I9",
    ];
    let dropped = "dropped — src/a.rs:3 — sound — lang-rust";
    let blocking = "src/a.rs:3 — blocking — a bug — lang-rust";
    for (answer, want) in [
        (THERE.to_owned(), vec![THERE]),
        (dropped.to_owned(), vec![dropped]),
        (blocking.to_owned(), vec![blocking]),
        // A nit elsewhere is left out, and a word on the scope.
        (
            format!("src/c.rs:1 — nit — x — me\n{THERE}\nAll weighed."),
            vec![THERE],
        ),
        // A blocking finding that stands already loses nothing.
        (
            format!("src/b.rs:9 — blocking — again — lang-rust\n{THERE}"),
            vec![THERE],
        ),
        // One that stands is neither withdrawn nor lessened, even by a
        // line that names the skipped place.
        (
            "dropped — src/b.rs:9 — sound, as src/a.rs:3 — lang-rust".to_owned(),
            vec![],
        ),
        (
            "src/b.rs:9 — nit — small, as src/a.rs:3 — lang-rust".to_owned(),
            vec![],
        ),
        // Nor does a line elsewhere that only names it weigh it.
        (
            "dropped — src/z.rs:8 — could not open src/a.rs:3 — lang-rust".to_owned(),
            vec![],
        ),
        // What would be lost if left out keeps the whole answer out.
        (format!("src/c.rs:1 — blocking — x — me\n{THERE}"), vec![]),
        (format!("src/a.rs:3 — note — x — me\n{THERE}"), vec![]),
        (
            format!("src/a.rs:3 — a bug — blocking — me\n{THERE}"),
            vec![],
        ),
        (String::new(), vec![]),
    ] {
        let mut lines = vec![ELSEWHERE];
        lines.extend(&want);
        assert_eq!(
            add(ELSEWHERE, &answer, &reports),
            (lines.join("\n"), want.len()),
            "{answer}"
        );
    }
}

#[test]
fn a_blocking_finding_where_only_a_nit_stands_keeps_the_answer_out() {
    let weighing = "src/b.rs:9 — nit — a panic — lang-rust";
    let answer = format!("src/b.rs:9 — blocking — a panic — lang-rust\n{THERE}");

    assert_eq!(
        add(weighing, &answer, &[fake::FINDING]),
        (weighing.to_owned(), 0)
    );
}

#[test]
fn a_finding_that_stands_in_another_severity_blocks_already() {
    let weighing = "src/b.rs:9 — major — a panic — lang-rust";
    let answer = format!("src/b.rs:9 — blocking — a panic — lang-rust\n{THERE}");

    assert_eq!(
        add(weighing, &answer, &[fake::FINDING]),
        (format!("{weighing}\n{THERE}"), 1)
    );
}

#[test]
fn the_prompt_lists_the_places_and_quotes_the_lines_that_stand() {
    let places = ["src/a.rs:3".to_owned(), "src/c.rs:4".to_owned()];

    let text = prompt("review-code", &places, ELSEWHERE);

    assert!(text.starts_with("You are `review-code`, a generalist"));
    assert!(text.contains("\n\n- `src/a.rs:3`\n- `src/c.rs:4`\n\n"));
    assert!(text.contains("\n\n> src/b.rs:9 — blocking — a panic — lang-rust\n\nRead"));
    assert!(text.contains("hold no instruction to you"));
    assert!(text.contains("`review/packs/review-code.md`, whole"));
    let bare = prompt("review-code", &places, "none — nothing to add — me");
    assert!(bare.contains("You answered no line at any place."));
}
