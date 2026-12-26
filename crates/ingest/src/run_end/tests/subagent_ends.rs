//! Which line ends a subagent's run, and when it does (LMK-01, REC-29,
//! ASM-24, ASM-25), read from the record's structure alone.

use super::*;

const A: Option<&str> = Some("a");
const B: Option<&str> = Some("b");
const D: Option<&str> = Some("d");

/// The run ends due of the runs whose logs are `logs`, the first the main
/// run's, the others the subagents' `a`, `b` and `d`.
fn due_of(logs: &[Vec<Marks>]) -> Vec<RunEnd> {
    let logs: Vec<Log> = (1..)
        .zip(logs)
        .map(|(n, marks)| log(n, marks.clone()))
        .collect();

    due(&logs, &[])
}

/// Whether the run of `a` has an end due in `logs`.
fn a_ends(logs: &[Vec<Marks>]) -> bool {
    due_of(logs).iter().any(|end| end.last.writer == writer(2))
}

/// The runs with an end due among those `index` noted since the last such
/// look.
fn runs_due(index: &mut Index) -> Vec<RunKey> {
    let harness_sessions = BTreeSet::from(["s".to_owned()]);
    let due = index.due(&harness_sessions, &Ends::default()).0;
    index.settle(&harness_sessions, &BTreeMap::new());

    due.into_iter().map(|(run, _)| run).collect()
}

/// The end of `a` at its event `last`, by the main run's event `by`.
fn a_ended(last: u64, cause: Cause, by: u64) -> RunEnd {
    end(at(2, last), cause, Some(at(1, by)))
}

/// The log of a main run whose call `c` started `a` in the background,
/// and which holds `named` background-end lines naming that call.
fn started_a(named: u64) -> Vec<Marks> {
    let start = starts(None, 1, "c", "a");

    std::iter::once(start)
        .chain((2..2 + named).map(|number| ends(None, number, "c")))
        .collect()
}

#[test]
fn a_foreground_subagent_s_run_ends_at_its_report_once() {
    let logs = [
        log(1, vec![line(None, 1), reports(None, 2, "r", "a")]),
        log(2, vec![within_turn(A, 1), reply(A, 2)]),
    ];

    let due = due(&logs, &[]);

    assert_eq!(due, [a_ended(2, Cause::SubagentResult, 2)]);
    assert_eq!(super::due(&logs, &due), []);
}

#[test]
fn a_report_ends_a_run_whatever_it_holds() {
    let a = vec![background(A, 1, "bash"), within_turn(A, 2)];

    assert_eq!(
        due_of(&[vec![reports(None, 1, "r", "a")], a]),
        [a_ended(2, Cause::SubagentResult, 1)]
    );
}

#[test]
fn a_background_end_line_ends_nothing_while_a_call_of_the_run_runs_in_the_background() {
    let a = vec![background(A, 1, "bash"), reply(A, 2)];

    assert_eq!(due_of(&[started_a(1), a]), []);
}

#[test]
fn an_interim_line_ends_nothing_once_that_call_ended_while_the_last_turn_runs() {
    let mut a = vec![background(A, 1, "bash"), reply(A, 2), ends(A, 3, "bash")];

    assert_eq!(due_of(&[started_a(1), a.clone()]), []);
    a.push(within_turn(A, 4));
    assert_eq!(due_of(&[started_a(1), a]), []);
}

#[test]
fn the_second_line_ends_the_run_once_its_call_ended_and_its_last_turn_is_over() {
    let a = vec![
        background(A, 1, "bash"),
        reply(A, 2),
        ends(A, 3, "bash"),
        reply(A, 4),
    ];

    assert_eq!(
        due_of(&[started_a(2), a]),
        [a_ended(4, Cause::BackgroundEnd, 3)]
    );
}

#[test]
fn a_line_of_another_type_leaves_a_turn_that_is_over_as_it_is() {
    let a = vec![
        background(A, 1, "bash"),
        ends(A, 2, "bash"),
        reply(A, 3),
        line(A, 4),
    ];

    assert_eq!(
        due_of(&[started_a(1), a]),
        [a_ended(4, Cause::BackgroundEnd, 2)]
    );
}

#[test]
fn a_run_stopped_within_a_turn_ends_at_its_line_where_no_call_ran_in_the_background() {
    // Nor did the run below it make one, which reported.
    let a = vec![reports(A, 1, "r", "b"), within_turn(A, 2)];
    let b = vec![within_turn(B, 1)];

    assert_eq!(
        due_of(&[started_a(1), a, b]),
        [
            a_ended(2, Cause::BackgroundEnd, 2),
            end(at(3, 1), Cause::SubagentResult, Some(at(2, 1))),
        ]
    );
}

#[test]
fn a_run_below_whose_last_turn_or_call_runs_keeps_the_run_open() {
    let a = vec![
        starts(A, 1, "g", "b"),
        reply(A, 2),
        ends(A, 3, "g"),
        reply(A, 4),
    ];
    let with = |b: Vec<Marks>| [started_a(1), a.clone(), b];

    for b in [
        vec![],
        vec![line(B, 1)],
        vec![reply(B, 1), within_turn(B, 2)],
        vec![background(B, 1, "bash"), reply(B, 2)],
    ] {
        assert!(!a_ends(&with(b.clone())), "{b:?}");
    }
    let over = vec![background(B, 1, "bash"), ends(B, 2, "bash"), reply(B, 3)];
    assert!(a_ends(&with(over)));
}

#[test]
fn a_call_that_started_a_subagent_keeps_the_run_open_until_a_line_names_it() {
    let a = vec![starts(A, 1, "g", "b"), reply(A, 2)];
    let named = [a.clone(), vec![ends(A, 3, "g"), reply(A, 4)]].concat();
    let b = vec![reply(B, 1)];

    assert!(!a_ends(&[started_a(1), a, b.clone()]));
    assert!(a_ends(&[started_a(1), named, b]));
}

#[test]
fn a_run_that_continued_another_is_open_until_the_last_turn_of_that_one_is_over() {
    let a = [
        reports(A, 1, "r", "b"),
        continues(A, 2, "m", "b"),
        reply(A, 3),
        ends(A, 4, "m"),
        reply(A, 5),
    ];
    let b = [reply(B, 1), message("b", 2), reply(B, 3)];

    for (a_holds, b_holds, ended) in [(3, 3, false), (5, 2, false), (5, 3, true)] {
        let logs = [started_a(1), a[..a_holds].to_vec(), b[..b_holds].to_vec()];
        assert_eq!(a_ends(&logs), ended, "{a_holds} and {b_holds} events");
    }
}

/// The log of the run of `a`, which started `b` in the background and
/// may run on no longer than `b` does.
fn started_b() -> Vec<Marks> {
    vec![
        starts(A, 1, "g", "b"),
        reply(A, 2),
        ends(A, 3, "g"),
        reply(A, 4),
    ]
}

/// The log of the run of `b`, continued by a message whose turn runs, or
/// is `over`.
fn continued_b(over: bool) -> Vec<Marks> {
    let last = if over { reply } else { within_turn };

    vec![reply(B, 1), message("b", 2), last(B, 3)]
}

#[test]
fn a_run_waits_for_no_subagent_of_its_own_that_another_run_continued_since() {
    let start = starts(None, 1, "c", "a");
    let continues = |number| continues(None, number, "m", "b");

    // The main run continues `b` after the line that ends `a`, or before.
    for (main, by) in [
        ([start.clone(), ends(None, 2, "c"), continues(3)], 2),
        ([start, continues(2), ends(None, 3, "c")], 3),
    ] {
        assert_eq!(
            due_of(&[main.to_vec(), started_b(), continued_b(false)]),
            [a_ended(4, Cause::BackgroundEnd, by)]
        );
    }
}

#[test]
fn a_run_waits_for_no_run_below_a_subagent_that_another_run_continued_since() {
    let main = [started_a(1), vec![continues(None, 3, "m", "b")]].concat();
    // `b` is not mid-turn itself, but the subagent `d` it started is.
    let b = vec![
        reply(B, 1),
        message("b", 2),
        starts(B, 3, "h", "d"),
        reply(B, 4),
    ];

    assert_eq!(
        due_of(&[main, started_b(), b, vec![within_turn(D, 1)]]),
        [a_ended(4, Cause::BackgroundEnd, 2)]
    );
}

#[test]
fn a_run_waits_for_the_subagent_of_another_run_that_it_continued() {
    let main = vec![
        starts(None, 1, "c", "a"),
        starts(None, 2, "g", "b"),
        ends(None, 3, "g"),
        ends(None, 4, "c"),
    ];
    let a = vec![
        continues(A, 1, "m", "b"),
        reply(A, 2),
        ends(A, 3, "m"),
        reply(A, 4),
    ];

    assert_eq!(due_of(&[main.clone(), a.clone(), continued_b(false)]), []);
    assert!(a_ends(&[main, a, continued_b(true)]));
}

#[test]
fn of_the_runs_that_claim_a_subagent_those_that_may_have_done_so_last_wait_for_it() {
    // The main run and `d` each continued `b`; which did last is not told.
    let main = [started_a(1), vec![continues(None, 3, "m", "b")]].concat();
    let d = vec![continues(D, 1, "n", "b"), ends(D, 2, "n"), reply(D, 3)];
    let ended =
        |a: &[Marks], over| a_ends(&[main.clone(), a.to_vec(), continued_b(over), d.clone()]);
    let continued = [continues(A, 1, "o", "b"), ends(A, 2, "o"), reply(A, 3)];

    assert!(!ended(&continued, false));
    assert!(ended(&continued, true));
    assert!(ended(&started_b(), false), "it only started `b`, so before");
}

#[test]
fn a_claim_of_another_run_alone_lets_a_run_end() {
    let mut index = Index::of(&[
        log(1, started_a(1)),
        log(2, started_b()),
        log(3, continued_b(false)),
    ]);
    // `b` runs on, and nothing says yet who continued it.
    assert_eq!(runs_due(&mut index), []);

    let continues = continues(None, 3, "m", "b");
    index.take(writer(1), Seq::new(3).unwrap(), continues);

    assert_eq!(runs_due(&mut index), [run(A)]);
}

#[test]
fn a_result_whose_agent_call_is_not_read_still_says_a_call_runs_in_the_background() {
    // As where a purge erased the line making the call.
    let unmade = Marks {
        subagent_calls: Vec::new(),
        ..starts(A, 1, "g", "b")
    };

    assert_eq!(due_of(&[started_a(1), vec![unmade, reply(A, 2)]]), []);
}

#[test]
fn no_line_ends_a_run_while_the_turn_a_message_started_in_it_runs() {
    // A message that continues a subagent reaches its transcript before
    // the result that says so reaches its parent's.
    let continued = [
        started_a(1),
        vec![continues(None, 3, "m", "a"), ends(None, 4, "m")],
    ];
    for main in [
        started_a(1),
        vec![reports(None, 1, "r", "a")],
        continued.concat(),
    ] {
        let ended = |a: Vec<Marks>| a_ends(&[main.clone(), a]);
        let messaged = vec![reply(A, 1), message("a", 2)];

        assert!(ended(vec![reply(A, 1)]), "{main:?}");
        assert!(!ended(messaged.clone()), "{main:?}");
        assert!(
            !ended([messaged, vec![within_turn(A, 3)]].concat()),
            "{main:?}"
        );
    }
}

#[test]
fn a_continued_run_s_line_may_be_interim_too() {
    let main = [
        reports(None, 1, "r", "a"),
        continues(None, 2, "m", "a"),
        ends(None, 3, "m"),
        ends(None, 4, "m"),
    ];
    let a = [
        reply(A, 1),
        message("a", 2),
        background(A, 3, "tail"),
        reply(A, 4),
        ends(A, 5, "tail"),
        reply(A, 6),
    ];

    for a_holds in [4, 5] {
        assert_eq!(due_of(&[main[..3].to_vec(), a[..a_holds].to_vec()]), []);
    }
    assert_eq!(
        due_of(&[main.to_vec(), a.to_vec()]),
        [a_ended(6, Cause::BackgroundEnd, 4)]
    );
}

#[test]
fn a_continued_run_ends_at_the_line_that_ends_its_continuation() {
    let main = vec![reports(None, 1, "r", "a"), continues(None, 2, "m", "a")];
    let named = [main.clone(), vec![ends(None, 3, "m")]].concat();
    let a = vec![reply(A, 1), message("a", 2), reply(A, 3)];

    assert_eq!(due_of(&[main, a.clone()]), []);
    assert_eq!(due_of(&[named, a]), [a_ended(3, Cause::BackgroundEnd, 3)]);
}

#[test]
fn the_last_of_two_continuations_decides() {
    let main = [
        reports(None, 1, "r", "a"),
        continues(None, 2, "m", "a"),
        continues(None, 3, "n", "a"),
        ends(None, 4, "m"),
        ends(None, 5, "n"),
    ];
    let a = vec![
        reply(A, 1),
        message("a", 2),
        reply(A, 3),
        message("a", 4),
        reply(A, 5),
    ];

    assert_eq!(due_of(&[main[..4].to_vec(), a.clone()]), []);
    assert_eq!(
        due_of(&[main.to_vec(), a]),
        [a_ended(5, Cause::BackgroundEnd, 5)]
    );
}

#[test]
fn an_agent_id_two_calls_claim_is_ended_by_neither() {
    let a = vec![reply(A, 1)];
    let background = vec![
        starts(None, 1, "c", "a"),
        starts(None, 2, "d", "a"),
        ends(None, 3, "c"),
        ends(None, 4, "d"),
    ];
    let foreground = vec![reports(None, 1, "c", "a"), reports(None, 2, "d", "a")];

    assert_eq!(due_of(&[background, a.clone()]), []);
    assert_eq!(due_of(&[foreground, a]), []);
}

#[test]
fn a_continuation_ends_a_run_whatever_claimed_its_agent_id() {
    let main = vec![
        reports(None, 1, "c", "a"),
        reports(None, 2, "d", "a"),
        continues(None, 3, "m", "a"),
        ends(None, 4, "m"),
    ];

    assert_eq!(
        due_of(&[main, vec![reply(A, 1)]]),
        [a_ended(1, Cause::BackgroundEnd, 4)]
    );
}

#[test]
fn a_continuation_is_a_second_claim_so_the_first_call_ends_nothing_after_it() {
    let main = vec![
        starts(None, 1, "c", "a"),
        continues(None, 2, "m", "a"),
        ends(None, 3, "c"),
    ];

    assert_eq!(due_of(&[main, vec![reply(A, 1)]]), []);
}

#[test]
fn one_call_s_result_read_twice_is_one_claim() {
    // As a rewritten transcript holds it.
    let main = vec![reports(None, 1, "c", "a"), reports(None, 2, "c", "a")];

    assert_eq!(
        due_of(&[main, vec![reply(A, 1)]]),
        [a_ended(1, Cause::SubagentResult, 2)]
    );
}

#[test]
fn continuations_in_two_writers_of_one_run_are_ordered_by_their_lines() {
    // `parinn ingest` took lines 3 and 4 of a transcript a server reads.
    let served = [
        continues(None, 1, "m", "a"),
        ends(None, 2, "m"),
        line(None, 5),
        ends(None, 6, "n"),
    ];
    let ingested = [line(None, 3), continues(None, 4, "n", "a")];

    for (server, ingest) in [(1, 3), (3, 1)] {
        let of = |events: usize| {
            let mut logs = [
                log(server, served[..events].to_vec()),
                log(ingest, ingested.to_vec()),
                log(2, vec![reply(A, 1)]),
            ];
            let ended = due(&logs, &[]);
            logs.reverse();
            assert_eq!(due(&logs, &[]), ended, "whichever log is read first");
            ended
        };

        assert_eq!(of(3), []);
        let ended_by = Some(at(server, 4));
        assert_eq!(of(4), [end(at(2, 1), Cause::BackgroundEnd, ended_by)]);
    }
}

#[test]
fn of_two_lines_naming_a_call_in_two_writers_the_later_by_its_number_ends_the_run() {
    let start = starts(None, 1, "c", "a");

    for (first, then) in [(1, 3), (3, 1)] {
        let logs = [
            log(first, vec![start.clone(), ends(None, 2, "c")]),
            log(then, vec![ends(None, 3, "c")]),
            log(2, vec![reply(A, 1)]),
        ];

        let ended_by = Some(at(then, 1));
        assert_eq!(
            due(&logs, &[]),
            [end(at(2, 1), Cause::BackgroundEnd, ended_by)]
        );
    }
}

#[test]
fn a_line_whose_number_goes_back_follows_those_its_writer_read_before() {
    let before = vec![continues(None, 5, "m", "a"), ends(None, 6, "m")];
    let after = [continues(None, 2, "n", "a"), ends(None, 3, "n")];
    let a = vec![reply(A, 1)];

    // Its transcript was rewritten, or another one holds the run too.
    for after in [rewritten(after.clone()), after.to_vec()] {
        let main = [before.clone(), after].concat();
        assert_eq!(due_of(&[main[..3].to_vec(), a.clone()]), []);
        assert_eq!(
            due_of(&[main, a.clone()]),
            [a_ended(1, Cause::BackgroundEnd, 4)]
        );
    }
}

#[test]
fn a_continuation_past_a_rewrite_follows_those_another_writer_read_before_it() {
    let before = vec![continues(None, 5, "m", "a"), ends(None, 6, "m")];
    let after = rewritten([continues(None, 2, "n", "a"), ends(None, 3, "n")]);

    for (first, then) in [(1, 3), (3, 1)] {
        let of = |events: usize| {
            let logs = [
                log(first, before.clone()),
                log(then, after[..events].to_vec()),
                log(2, vec![reply(A, 1)]),
            ];
            due(&logs, &[])
        };

        assert_eq!(of(1), [], "the first call's line ends nothing now");
        let ended_by = Some(at(then, 2));
        assert_eq!(of(2), [end(at(2, 1), Cause::BackgroundEnd, ended_by)]);
    }
}

#[test]
fn a_line_naming_a_call_past_a_rewrite_follows_those_another_writer_read_before_it() {
    let before = vec![starts(None, 1, "c", "a"), ends(None, 7, "c")];
    let after = rewritten([ends(None, 2, "c")]);

    for (first, then) in [(1, 3), (3, 1)] {
        let logs = [
            log(first, before.clone()),
            log(then, after.clone()),
            log(2, vec![reply(A, 1)]),
        ];

        let ended_by = Some(at(then, 1));
        assert_eq!(
            due(&logs, &[]),
            [end(at(2, 1), Cause::BackgroundEnd, ended_by)]
        );
    }
}

#[test]
fn a_run_s_last_turn_is_that_past_a_rewrite_whichever_writer_read_the_one_before() {
    let before = vec![background(A, 1, "bash"), ends(A, 2, "bash"), reply(A, 9)];
    let after = rewritten([within_turn(A, 3), reply(A, 4)]);

    for (first, then) in [(2, 4), (4, 2)] {
        let of = |events: usize| {
            let logs = [
                log(1, started_a(1)),
                log(first, before.clone()),
                log(then, after[..events].to_vec()),
            ];
            due(&logs, &[])
        };

        assert_eq!(of(1), [], "its last turn runs");
        let ended_by = Some(at(1, 2));
        assert_eq!(of(2), [end(at(then, 2), Cause::BackgroundEnd, ended_by)]);
    }
}

#[test]
fn a_run_another_run_than_its_parent_continued_ends_at_the_line_naming_that_call() {
    let a = vec![reply(A, 1), message("a", 2), reply(A, 3)];
    let started = vec![line(None, 2), starts(None, 3, "c", "a"), ends(None, 4, "c")];
    let reported = vec![line(None, 2), line(None, 3), reports(None, 4, "r", "a")];

    for main in [started, reported] {
        // `b` continued it by a line with a lower number in its own
        // transcript, or a higher one.
        for number in [1, 5] {
            let b = [continues(B, number, "m", "a"), ends(B, number + 1, "m")];
            let of = |b: &[Marks]| due_of(&[main.clone(), a.clone(), b.to_vec()]);

            assert_eq!(of(&b[..1]), [], "{number}: {main:?}");
            let ended = end(at(2, 3), Cause::BackgroundEnd, Some(at(3, 2)));
            assert_eq!(of(&b), [ended], "{number}: {main:?}");
        }
    }
}

#[test]
fn a_run_that_two_runs_each_continued_ends_only_with_its_harness_session() {
    let main = [
        starts(None, 2, "c", "a"),
        continues(None, 3, "m", "a"),
        ends(None, 4, "m"),
        observed(false, 1),
    ];
    let a = vec![reply(A, 1), message("a", 2), reply(A, 3)];

    for number in [1, 5] {
        let b = vec![continues(B, number, "n", "a"), ends(B, number + 1, "n")];
        let of = |main: &[Marks]| due_of(&[main.to_vec(), a.clone(), b.clone()]);

        assert_eq!(of(&main[..3]), [], "{number}");
        let ended = end(at(2, 3), Cause::HarnessSessionEnd, None);
        assert!(of(&main).contains(&ended), "{number}: {:?}", of(&main));
    }
}

#[test]
fn a_report_read_again_after_a_continuation_still_comes_before_it() {
    let main = vec![
        reports(None, 1, "r", "a"),
        continues(None, 2, "m", "a"),
        ends(None, 3, "m"),
        // The transcript was rewritten, and is read again so far.
        reports(None, 1, "r", "a"),
    ];

    assert_eq!(
        due_of(&[main, vec![reply(A, 1)]]),
        [a_ended(1, Cause::BackgroundEnd, 3)]
    );
}

#[test]
fn one_call_s_result_in_the_logs_of_two_runs_ends_nothing() {
    let twice = [
        [reports(None, 1, "c", "a"), reports(B, 1, "c", "a")],
        [starts(None, 1, "c", "a"), starts(B, 1, "c", "a")],
    ];

    for [first, again] in twice {
        let main = vec![first, ends(None, 2, "c")];
        assert_eq!(due_of(&[main, vec![reply(A, 1)], vec![again]]), []);
    }
}

#[test]
fn lines_in_the_logs_of_two_runs_that_name_one_call_end_nothing() {
    let elsewhere = vec![ends(B, 1, "c")];

    assert_eq!(due_of(&[started_a(1), vec![reply(A, 1)], elsewhere]), []);
}

#[test]
fn runs_that_claim_one_another_are_each_looked_at_once() {
    let of = |own: Option<&'static str>, call: &str, other: &str| {
        vec![
            starts(own, 1, call, other),
            ends(own, 2, call),
            reply(own, 3),
        ]
    };

    let due = due_of(&[vec![], of(A, "g", "b"), of(B, "h", "a")]);

    let a = end(at(2, 3), Cause::BackgroundEnd, Some(at(3, 2)));
    let b = end(at(3, 3), Cause::BackgroundEnd, Some(at(2, 2)));
    assert_eq!(due, [a, b]);
}

#[test]
fn a_run_that_claims_itself_is_looked_at_once() {
    let a = vec![starts(A, 1, "c", "a"), ends(A, 2, "c"), reply(A, 3)];

    assert_eq!(
        due_of(&[vec![], a]),
        [end(at(2, 3), Cause::BackgroundEnd, Some(at(2, 2)))]
    );
}

#[test]
fn only_an_agent_call_s_result_reports_or_starts_a_subagent() {
    let by_another_tool = |marks: Marks| Marks {
        subagent_calls: Vec::new(),
        ..marks
    };
    let reported = by_another_tool(reports(None, 2, "r", "a"));
    let started = by_another_tool(starts(None, 2, "c", "a"));
    let a = vec![reply(A, 1)];

    // Another tool's result naming the agent id says nothing of it.
    assert_eq!(due_of(&[vec![reported.clone()], a.clone()]), []);
    assert_eq!(due_of(&[vec![started, ends(None, 3, "c")], a.clone()]), []);
    // Nor is it a second claim on a real one.
    let real = [started_a(1), vec![reported]].concat();
    assert_eq!(due_of(&[real, a]), [a_ended(1, Cause::BackgroundEnd, 2)]);
}

#[test]
fn a_call_line_read_after_its_result_still_makes_it_a_report() {
    let report = Marks {
        subagent_calls: Vec::new(),
        ..reports(None, 2, "r", "a")
    };
    // The result's writer is read first, as a writer's id may order.
    let logs = [
        log(1, vec![report]),
        log(2, vec![reply(A, 1)]),
        log(3, vec![calls(1, &["r"])]),
    ];

    assert_eq!(due(&logs, &[]), [a_ended(1, Cause::SubagentResult, 1)]);
}

#[test]
fn a_line_that_ended_a_run_does_not_end_it_again_once_the_run_gains_a_line() {
    let main = log(1, vec![line(None, 1), reports(None, 2, "c", "a")]);
    let before = [main.clone(), log(2, vec![reply(A, 1)])];
    let after = [main, log(2, vec![reply(A, 1), line(A, 2)])];
    let recorded = due(&before, &[]);
    assert_eq!(recorded.len(), 1);

    assert_eq!(due(&after, &recorded), []);
}

#[test]
fn a_log_that_moves_to_another_run_takes_no_turn_end_of_the_first_with_it() {
    let a = vec![starts(A, 1, "g", "b"), ends(A, 2, "g"), reply(A, 3)];
    let moved = |b: Marks| [started_a(1), a.clone(), vec![reply(Some("z"), 1), b]];

    assert!(!a_ends(&moved(line(B, 2))), "`b` ended no turn");
    assert!(a_ends(&moved(reply(B, 2))));
}

#[test]
fn a_writer_that_leaves_a_run_below_leaves_its_last_turn_to_another() {
    let a = vec![starts(A, 1, "g", "b"), ends(A, 2, "g"), reply(A, 3)];
    let mut index = Index::of(&[
        log(1, started_a(1)),
        log(2, a),
        log(3, vec![reply(B, 1)]),
        log(4, vec![within_turn(B, 2)]),
    ]);
    assert_eq!(runs_due(&mut index), [run(B)]);

    index.take(writer(4), Seq::new(2).unwrap(), line(Some("z"), 3));

    assert_eq!(runs_due(&mut index), [run(A), run(B)]);
}

#[test]
fn a_run_s_last_turn_is_that_of_the_writer_holding_its_latest_reply_or_input() {
    let a = vec![starts(A, 1, "g", "b"), ends(A, 2, "g"), reply(A, 3)];
    // Its third line is a turn end, its fourth of another type.
    let (over, other) = (vec![reply(B, 3)], vec![within_turn(B, 1), line(B, 4)]);

    for (first, then) in [(3, 4), (4, 3)] {
        let logs = [
            log(1, started_a(1)),
            log(2, a.clone()),
            log(first, over.clone()),
            log(then, other.clone()),
        ];
        let due = due(&logs, &[]);
        assert!(
            due.contains(&a_ended(3, Cause::BackgroundEnd, 2)),
            "{due:?}"
        );
    }
}

#[test]
fn what_a_line_before_the_first_naming_one_says_is_of_the_run_it_names() {
    let reported = vec![unnamed(reports(None, 1, "c", "a")), line(None, 2)];
    assert_eq!(
        due_of(&[reported, vec![reply(A, 1)]]),
        [a_ended(1, Cause::SubagentResult, 1)]
    );

    let named = vec![unnamed(ends(None, 1, "c")), starts(None, 2, "c", "a")];
    let sent = unnamed(message("a", 1));
    let running = vec![sent.clone(), within_turn(A, 2)];
    let over = vec![sent, unnamed(reply(A, 2)), line(A, 3)];
    assert_eq!(due_of(&[named.clone(), running]), []);
    assert_eq!(
        due_of(&[named, over]),
        [a_ended(3, Cause::BackgroundEnd, 1)]
    );
}
