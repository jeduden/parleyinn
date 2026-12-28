use super::*;
use crate::event_marks::{Answer, Observation};
use crate::run_end::tests::{
    background, calls, continues, ends, message, place, reply, reports, rewritten, starts,
    within_turn,
};
use crate::run_end::{Cause, due};

pub(crate) fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

pub(crate) fn run(agent: Option<&str>) -> RunKey {
    RunKey {
        agent_id: agent.map(str::to_owned),
        harness_session: "s".to_owned(),
    }
}

fn at(n: u8, seq: u64) -> Address {
    Address::new(writer(n), Seq::new(seq).unwrap())
}

fn line(number: u64) -> Marks {
    Marks {
        line: place(number),
        run: Some(run(None)),
        ..Marks::default()
    }
}

fn typed(number: u64) -> Marks {
    Marks {
        turn: Some(Turn::User),
        ..line(number)
    }
}

/// The start (`true`) or end observation of the harness session `s`,
/// whose hook order is `order`.
pub(crate) fn observed(start: bool, order: u64) -> Marks {
    Marks {
        harness_session_observed: Some(Observation {
            harness_session: "s".to_owned(),
            start,
            hook_order: Some(order),
        }),
        ..Marks::default()
    }
}

pub(crate) fn log(n: u8, marks: Vec<Marks>) -> Log {
    Log {
        writer: writer(n),
        events: marks
            .into_iter()
            .zip(1..)
            .map(|(f, seq)| (Seq::new(seq).unwrap(), f))
            .collect(),
    }
}

fn shape(spans: &[Span]) -> Vec<(u64, u64, &'static str, bool)> {
    spans
        .iter()
        .map(|s| (s.from.get(), s.to.get(), s.start.as_str(), s.closed))
        .collect()
}

#[test]
fn a_span_starts_at_each_turn_and_compaction_and_the_last_stays_open() {
    let tool = Marks {
        turn: Some(Turn::Tool),
        ..line(3)
    };
    let compaction = Marks {
        compaction: true,
        ..line(4)
    };
    let logs = [log(
        1,
        vec![
            observed(true, 1),
            typed(1),
            line(2),
            tool,
            compaction,
            line(5),
        ],
    )];

    let spans = derive(&logs, &[]);

    assert_eq!(
        shape(&spans),
        [
            (1, 3, "user_turn", true),
            (4, 4, "tool_turn", true),
            (5, 6, "compaction", false),
        ]
    );
}

#[test]
fn a_turn_whose_line_does_not_show_who_supplied_it_is_named_just_a_turn() {
    for turn in [Turn::Typed, Turn::Delegated] {
        let other = Marks {
            turn: Some(turn),
            ..line(2)
        };

        let spans = derive(&[log(1, vec![typed(1), other])], &[]);

        assert_eq!(
            shape(&spans),
            [(1, 1, "user_turn", true), (2, 2, "turn", false)],
            "{turn:?}"
        );
    }
}

/// The log of a main run whose subagent `a` reported in the foreground
/// and was then continued.
fn reported_and_continued() -> [Log; 1] {
    let sends = Marks {
        message_calls: vec!["m".to_owned()],
        ..within_turn(None, 4)
    };

    [log(
        1,
        vec![
            line(1),
            calls(2, &["c"]),
            result(reports(None, 3, "c", "a")),
            sends,
            continues(None, 5, "m", "a"),
            line(6),
        ],
    )]
}

#[test]
fn a_subagent_start_and_each_report_start_a_span() {
    assert_eq!(
        shape(&derive(&reported_and_continued(), &[])),
        [
            (1, 1, "writer_start", true),
            (2, 2, "subagent_start", true),
            (3, 3, "subagent_end", true),
            (4, 6, "subagent_start", false),
        ]
    );
}

#[test]
fn a_line_only_a_run_end_names_starts_no_span() {
    let [main] = reported_and_continued();
    let logs = [main, log(2, vec![reply(Some("a"), 1)])];
    let end = RunEnd {
        last: at(2, 1),
        cause: Cause::BackgroundEnd,
        ended_by: Some(at(1, 6)),
    };
    let spans = |ends: &[RunEnd]| {
        let mut spans = derive(&logs, ends);
        let last = spans.pop().unwrap();
        (spans, (last.writer, last.closed))
    };

    let (main_run_s, a_s) = spans(&[]);

    assert_eq!(main_run_s.last().map(|s| s.to.get()), Some(6));
    assert_eq!(a_s, (writer(2), false));
    // The run end closes the span of `a`, and splits none at line 6.
    assert_eq!(spans(&[end]), (main_run_s, (writer(2), true)));
}

#[test]
fn a_run_end_closes_the_last_span_and_what_follows_is_a_new_one() {
    let logs = [log(1, vec![typed(1), line(2), line(3)])];
    let end = |seq| RunEnd {
        last: at(1, seq),
        cause: Cause::HarnessSessionEnd,
        ended_by: None,
    };

    assert_eq!(
        shape(&derive(&logs, &[end(3)])),
        [(1, 3, "user_turn", true)]
    );
    assert_eq!(
        shape(&derive(&logs, &[end(2)])),
        [(1, 2, "user_turn", true), (3, 3, "after_run_end", false)]
    );
}

#[test]
fn a_run_end_closes_a_span_of_hook_observations_alone() {
    // Its harness session ends and resumes twice with no line in between,
    // under one MCP server, so in one run seat.
    let idle = vec![
        line(1),
        observed(false, 2),
        observed(true, 3),
        observed(false, 4),
        observed(true, 5),
    ];
    let went_on = [idle.clone(), vec![typed(2)]].concat();
    let ends = [2, 4].map(|seq| RunEnd {
        last: at(1, seq),
        cause: Cause::HarnessSessionEnd,
        ended_by: None,
    });

    for (events, last) in [
        (idle, (5, 5, "after_run_end", false)),
        (went_on, (5, 6, "user_turn", false)),
    ] {
        assert_eq!(
            shape(&derive(&[log(1, events)], &ends)),
            [
                (1, 2, "writer_start", true),
                (3, 4, "after_run_end", true),
                last,
            ]
        );
    }
}

#[test]
fn a_new_writer_s_leading_hook_observations_join_the_span_of_its_first_line() {
    let resumed = vec![
        observed(true, 2),
        observed(false, 3),
        observed(true, 4),
        typed(2),
    ];

    let spans = derive(&[log(1, vec![line(1)]), log(2, resumed)], &[]);

    assert_eq!(
        shape(&spans),
        [(1, 1, "writer_start", true), (1, 4, "user_turn", false)]
    );
}

#[test]
fn a_turn_names_the_span_it_starts_whatever_span_boundary_it_falls_on() {
    let message = |number, agent| Marks {
        turn: Some(Turn::Tool),
        run: Some(run(agent)),
        ..line(number)
    };
    let end = RunEnd {
        last: at(1, 2),
        cause: Cause::HarnessSessionEnd,
        ended_by: None,
    };

    for (span_boundary, first, ends) in [
        ("after a run end", message(3, None), vec![end]),
        ("at a new generation", message(2, None), Vec::new()),
        ("in another run", message(3, Some("a")), Vec::new()),
    ] {
        let spans = derive(&[log(1, vec![line(1), line(2), first])], &ends);

        let starts: Vec<_> = spans
            .iter()
            .map(|s| (s.from.get(), s.to.get(), s.start.as_str()))
            .collect();
        assert_eq!(
            starts,
            [(1, 2, "writer_start"), (3, 3, "tool_turn")],
            "{span_boundary}"
        );
    }
}

#[test]
fn a_new_generation_starts_a_span() {
    let before = vec![line(1), line(2)];
    let at = |first: u64| rewritten([line(first), line(first + 1)]);
    // The transcript was rewritten from a line read before, or past those
    // that another writer had read; or a number goes back in one
    // generation.
    for after in [
        at(1),
        at(2),
        at(3),
        at(9),
        vec![line(1), line(2)],
        vec![line(2), line(3)],
    ] {
        let spans = derive(&[log(1, [before.clone(), after.clone()].concat())], &[]);

        assert_eq!(
            shape(&spans),
            [
                (1, 2, "writer_start", true),
                (3, 4, "transcript_generation", false)
            ],
            "{after:?}"
        );
    }
}

#[test]
fn a_rewritten_run_s_latest_span_is_that_of_the_writer_that_read_on() {
    let before = vec![typed(1), line(2), typed(9), line(10)];
    let after = [rewritten([line(3), line(4)]), vec![observed(true, 2)]].concat();

    for (first, then) in [(1, 2), (2, 1)] {
        let logs = [log(first, before.clone()), log(then, after.clone())];
        let end = RunEnd {
            last: at(first, 4),
            cause: Cause::HarnessSessionEnd,
            ended_by: None,
        };

        let spans = derive(&logs, &[end]);

        let of = |n, from, to| (writer(n), from, to);
        assert_eq!(
            placed(&spans),
            [of(first, 1, 2), of(first, 3, 4), of(then, 1, 3)]
        );
        let closed: Vec<_> = spans.iter().map(|s| s.closed).collect();
        assert_eq!(closed, [true, true, false]);
    }
}

#[test]
fn a_writer_s_spans_keep_the_order_of_its_events_so_its_latest_is_the_open_one() {
    let end = RunEnd {
        last: at(1, 4),
        cause: Cause::HarnessSessionEnd,
        ended_by: None,
    };
    let before = vec![typed(1), line(2), typed(3)];

    // The transcript is rewritten from before its latest turn, or another
    // one holds the run too.
    for after in [rewritten([line(2), line(3)]), vec![line(2), line(3)]] {
        assert_eq!(
            shape(&derive(&[log(1, [before.clone(), after].concat())], &[])),
            [
                (1, 2, "user_turn", true),
                (3, 3, "user_turn", true),
                (4, 5, "transcript_generation", false),
            ]
        );
    }
    // The harness session ended and was resumed, with no line since.
    let resumed = [before, vec![observed(false, 2), observed(true, 3)]].concat();
    assert_eq!(
        shape(&derive(&[log(1, resumed)], &[end])),
        [
            (1, 2, "user_turn", true),
            (3, 4, "user_turn", true),
            (5, 5, "after_run_end", false),
        ]
    );
}

#[test]
fn a_message_that_starts_a_run_and_continues_none_starts_no_span() {
    let message = Marks {
        message_calls: vec!["m".to_owned()],
        ..line(2)
    };
    let started = Marks {
        answer: Some(Answer::Started {
            call: "m".to_owned(),
            agent: "a".to_owned(),
            continued: false,
        }),
        ..line(3)
    };
    let logs = [log(1, vec![line(1), message, started])];

    assert_eq!(shape(&derive(&logs, &[])), [(1, 3, "writer_start", false)]);
}

#[test]
fn no_span_holds_two_writers_or_two_runs_and_only_a_run_s_latest_is_open() {
    let other = Marks {
        run: Some(run(Some("a"))),
        ..line(1)
    };
    let logs = [
        log(2, vec![line(3), line(4)]),
        log(1, vec![line(1), line(2)]),
        log(3, vec![other.clone()]),
        log(4, vec![Marks::default()]),
    ];

    let spans = derive(&logs, &[]);

    let got: Vec<_> = spans
        .iter()
        .map(|s| (s.run.name(), s.writer, s.closed))
        .collect();
    assert_eq!(
        got,
        [
            ("s".to_owned(), writer(1), true),
            ("s".to_owned(), writer(2), false),
            ("s/a".to_owned(), writer(3), false),
        ]
    );
    assert_eq!(
        shape(&spans),
        [
            (1, 2, "writer_start", true),
            (1, 2, "writer_start", false),
            (1, 1, "writer_start", false),
        ]
    );
}

#[test]
fn a_writer_whose_lines_move_to_another_run_starts_that_run_s_span() {
    let other = Marks {
        run: Some(run(Some("a"))),
        ..line(1)
    };

    let moved = derive(&[log(1, vec![line(1), other])], &[]);
    assert_eq!(
        shape(&moved),
        [(1, 1, "writer_start", false), (2, 2, "writer_start", false)]
    );
    let runs: Vec<_> = moved.iter().map(|s| s.run.name()).collect();
    assert_eq!(runs, ["s", "s/a"]);
}

#[test]
fn a_span_with_no_line_yet_takes_in_no_line_of_another_run() {
    let other = Marks {
        run: Some(run(Some("a"))),
        ..line(1)
    };
    let end = RunEnd {
        last: at(1, 1),
        cause: Cause::HarnessSessionEnd,
        ended_by: None,
    };

    // After its run's end the writer holds a start observation alone.
    let spans = derive(&[log(1, vec![line(1), observed(true, 1), other])], &[end]);

    assert_eq!(placed(&spans), [1, 2, 3].map(|seq| (writer(1), seq, seq)));
    let runs: Vec<_> = spans.iter().map(|s| s.run.name()).collect();
    assert_eq!(runs, ["s", "s", "s/a"]);
}

/// The transcript lines `numbers` of the run of `agent`.
fn lines(agent: Option<&str>, numbers: &[u64]) -> Vec<Marks> {
    let line = |number: &u64| Marks {
        run: Some(run(agent)),
        ..line(*number)
    };

    numbers.iter().map(line).collect()
}

/// Each span's writer and the seqs it lies between.
fn placed(spans: &[Span]) -> Vec<(WriterId, u64, u64)> {
    spans
        .iter()
        .map(|s| (s.writer, s.from.get(), s.to.get()))
        .collect()
}

#[test]
fn a_span_starts_where_a_run_s_lines_come_back_to_a_writer_they_left() {
    // `parinn ingest` took lines 4 and 5 of a transcript a server reads.
    let logs = [
        log(1, lines(None, &[1, 2, 3, 6, 7, 8])),
        log(2, lines(None, &[4, 5])),
    ];
    let end = RunEnd {
        last: at(1, 6),
        cause: Cause::HarnessSessionEnd,
        ended_by: None,
    };

    for (ends, closed) in [(vec![], false), (vec![end], true)] {
        let spans = derive(&logs, &ends);

        let writers: Vec<_> = spans.iter().map(|s| s.writer).collect();
        assert_eq!(writers, [writer(1), writer(2), writer(1)]);
        assert_eq!(
            shape(&spans),
            [
                (1, 3, "writer_start", true),
                (1, 2, "writer_start", true),
                (4, 6, "writer_start", closed),
            ]
        );
    }
}

#[test]
fn lines_no_other_writer_of_the_run_holds_split_no_span() {
    for (other, holds) in [
        ("no other writer", vec![]),
        ("a writer of another run", lines(Some("a"), &[4, 5])),
        ("a writer of the run, later lines", lines(None, &[9])),
    ] {
        let logs = [log(1, lines(None, &[1, 2, 3, 6, 7, 8])), log(2, holds)];

        let spans = derive(&logs, &[]);

        let served: Vec<_> = placed(&spans)
            .into_iter()
            .filter(|(by, ..)| *by == writer(1))
            .collect();
        assert_eq!(served, [(writer(1), 1, 6)], "{other}");
    }
}

#[test]
fn a_run_s_spans_are_its_lines_in_order_split_where_they_move_to_another_writer() {
    // Every way six lines can fall to a run's two writers, to another
    // run's, or to none.
    for way in 0..4_usize.pow(6) {
        let holders: Vec<usize> = (0..6).map(|n| way / 4_usize.pow(n) % 4).collect();
        let held = |by: usize| -> Vec<u64> {
            let numbered = (1..).zip(&holders);
            numbered
                .filter(|(_, h)| **h == by)
                .map(|(n, _)| n)
                .collect()
        };
        let logs = [
            log(0, lines(None, &held(0))),
            log(1, lines(None, &held(1))),
            log(2, lines(Some("a"), &held(2))),
        ];
        let mut want: Vec<(WriterId, u64, u64)> = Vec::new();
        let mut seqs = [0; 2];
        for by in holders.iter().filter(|h| **h < 2) {
            seqs[*by] += 1;
            let holder = writer(u8::try_from(*by).unwrap());
            match want.last_mut() {
                Some((last, _, to)) if *last == holder => *to = seqs[*by],
                _ => want.push((holder, seqs[*by], seqs[*by])),
            }
        }

        let spans = derive(&logs, &[]);

        let run: Vec<Span> = spans
            .into_iter()
            .filter(|s| s.run.agent_id.is_none())
            .collect();
        assert_eq!(placed(&run), want, "lines held by {holders:?}");
        let open: Vec<usize> = (0..run.len()).filter(|i| !run[*i].closed).collect();
        let last: Vec<usize> = run.len().checked_sub(1).into_iter().collect();
        assert_eq!(open, last, "lines held by {holders:?}");
    }
}

#[test]
fn a_refused_line_changes_nothing_of_what_starts_at_the_line_after_it() {
    let end = RunEnd {
        last: at(1, 2),
        cause: Cause::HarnessSessionEnd,
        ended_by: None,
    };
    let other = Marks {
        run: Some(run(Some("a"))),
        ..line(4)
    };

    for (first, ends, start) in [
        (typed(4), vec![], "user_turn"),
        (line(4), vec![end], "after_run_end"),
        (other, vec![], "writer_start"),
    ] {
        let spans = derive(&[log(1, vec![line(1), line(2), first])], &ends);

        let starts: Vec<_> = spans
            .iter()
            .map(|s| (s.from.get(), s.to.get(), s.start.as_str()))
            .collect();
        assert_eq!(starts, [(1, 2, "writer_start"), (3, 3, start)]);
    }
}

#[test]
fn a_span_a_run_end_started_keeps_its_name_where_its_first_line_comes_back() {
    let end = RunEnd {
        last: at(1, 2),
        cause: Cause::HarnessSessionEnd,
        ended_by: None,
    };
    let resumed = [lines(None, &[1, 2]), vec![observed(true, 1), line(5)]].concat();
    let logs = [log(1, resumed), log(2, lines(None, &[3, 4]))];

    let spans = derive(&logs, &[end]);

    let writers: Vec<_> = spans.iter().map(|s| s.writer).collect();
    assert_eq!(writers, [writer(1), writer(2), writer(1)]);
    assert_eq!(
        shape(&spans),
        [
            (1, 2, "writer_start", true),
            (1, 2, "writer_start", true),
            (3, 4, "after_run_end", false),
        ]
    );
}

#[test]
fn the_order_the_logs_arrive_in_changes_nothing() {
    let mut logs = vec![log(1, vec![typed(1), line(2)]), log(2, vec![typed(3)])];
    let spans = derive(&logs, &[]);
    logs.reverse();

    assert_eq!(derive(&logs, &[]), spans);
}

#[test]
fn another_tool_s_result_naming_an_agent_id_ends_no_subagent() {
    let report = |call: &str| Marks {
        answer: Some(Answer::Report {
            call: call.to_owned(),
            agent: "a".to_owned(),
        }),
        ..line(3)
    };
    let made = Marks {
        subagent_calls: vec!["c".to_owned()],
        ..line(2)
    };
    let logs = |call| [log(1, vec![line(1), made.clone(), report(call)])];

    assert_eq!(
        shape(&derive(&logs("c"), &[])),
        [
            (1, 1, "writer_start", true),
            (2, 2, "subagent_start", true),
            (3, 3, "subagent_end", false),
        ]
    );
    assert_eq!(
        shape(&derive(&logs("x"), &[])),
        [
            (1, 1, "writer_start", true),
            (2, 3, "subagent_start", false),
        ]
    );
}

#[test]
fn a_message_in_one_writer_starts_a_span_when_another_s_result_continues_its_run() {
    let message = Marks {
        message_calls: vec!["m".to_owned()],
        ..line(2)
    };
    let resumed = Marks {
        answer: Some(Answer::Started {
            call: "m".to_owned(),
            agent: "a".to_owned(),
            continued: true,
        }),
        ..line(3)
    };
    let logs = [log(1, vec![line(1), message]), log(2, vec![resumed])];

    let spans = derive(&logs, &[]);

    assert_eq!(
        shape(&spans),
        [
            (1, 1, "writer_start", true),
            (2, 2, "subagent_start", true),
            (1, 1, "writer_start", false),
        ]
    );
}

/// `marks` of a tool result, without the call it answers.
fn result(marks: Marks) -> Marks {
    Marks {
        subagent_calls: Vec::new(),
        ..marks
    }
}

/// The logs of a main run whose subagent `f` reported in the foreground
/// and whose subagent `b` ran in the background: a call of its own still
/// ran at the first background-end line naming it, and a message
/// continued it after the second.
fn with_subagents() -> [Log; 3] {
    let b = Some("b");
    let task = |agent| Marks {
        turn: Some(Turn::Delegated),
        ..within_turn(Some(agent), 1)
    };
    let sends = Marks {
        message_calls: vec!["m".to_owned()],
        ..within_turn(None, 7)
    };

    [
        log(
            1,
            vec![
                line(1),
                calls(2, &["b", "r"]),
                result(starts(None, 3, "b", "b")),
                result(reports(None, 4, "r", "f")),
                ends(None, 5, "b"),
                ends(None, 6, "b"),
                sends,
                continues(None, 8, "m", "b"),
                ends(None, 9, "m"),
            ],
        ),
        log(
            2,
            vec![
                task("b"),
                background(b, 2, "bash"),
                reply(b, 3),
                ends(b, 4, "bash"),
                reply(b, 5),
                message("b", 6),
                reply(b, 7),
            ],
        ),
        log(3, vec![task("f")]),
    ]
}

#[test]
fn a_subagent_s_end_starts_a_span_whether_or_not_a_run_end_names_its_line() {
    let logs = with_subagents();
    let named =
        |ends: &[RunEnd]| -> Vec<Address> { ends.iter().filter_map(|e| e.ended_by).collect() };
    // Read as they were written, both ends of `b` are recorded; read
    // later, its last alone; and only by `parinn ingest`, none.
    let mut before = logs.clone();
    before[0].events.truncate(6);
    before[1].events.truncate(5);
    let mut live = due(&before, &[]);
    live.extend(due(&logs, &live));
    assert_eq!(named(&live), [at(1, 6), at(1, 4), at(1, 9)]);
    let late = due(&logs, &[]);
    assert_eq!(named(&late), [at(1, 9), at(1, 4)]);

    for ends in [&live[..], &late, &[]] {
        let starts: Vec<_> = derive(&logs, ends)
            .iter()
            .map(|s| (s.run.name(), s.from.get(), s.to.get(), s.start.as_str()))
            .collect();
        let span = |run: &str, from, to, start| (run.to_owned(), from, to, start);
        assert_eq!(
            starts,
            [
                span("s", 1, 1, "writer_start"),
                span("s", 2, 3, "subagent_start"),
                // The interim background-end line at 5 starts nothing.
                span("s", 4, 5, "subagent_end"),
                span("s", 6, 6, "subagent_end"),
                span("s", 7, 8, "subagent_start"),
                span("s", 9, 9, "subagent_end"),
                span("s/b", 1, 5, "turn"),
                span("s/b", 6, 7, "tool_turn"),
                span("s/f", 1, 1, "turn"),
            ]
        );
    }
}

/// Where each span of the main run starts, and why, while its log holds
/// the first `main` events of [`with_subagents`] and that of `b` the first
/// `b` of its own.
fn main_run_s_spans(main: usize, b: usize) -> Vec<(u64, &'static str)> {
    let mut logs = with_subagents();
    logs[0].events.truncate(main);
    logs[1].events.truncate(b);

    derive(&logs, &[])
        .iter()
        .filter(|s| s.run.agent_id.is_none())
        .map(|s| (s.from.get(), s.start.as_str()))
        .collect()
}

#[test]
fn a_background_end_line_that_may_be_interim_starts_no_span() {
    let reported = [
        (1, "writer_start"),
        (2, "subagent_start"),
        (4, "subagent_end"),
    ];

    // The call of `b` runs, then ended while its turn runs on.
    for b in [3, 4] {
        assert_eq!(main_run_s_spans(5, b), reported, "{b} events of `b`");
    }
    let ended = [&reported[..], &[(6, "subagent_end")]].concat();
    assert_eq!(main_run_s_spans(6, 5), ended);
}

#[test]
fn a_subagent_s_end_still_starts_its_span_while_the_subagent_runs_on() {
    let continued = [
        (1, "writer_start"),
        (2, "subagent_start"),
        (4, "subagent_end"),
        (6, "subagent_end"),
        (7, "subagent_start"),
    ];

    // The line naming the call that continued it may be interim.
    for main in [8, 9] {
        assert_eq!(main_run_s_spans(main, 6), continued, "{main} events");
    }
}

/// The events of the main run at which a `subagent_end` span starts,
/// where its log and those of the runs of `a` and `b` hold these.
fn subagent_end_spans(main: &[Marks], a: &[Marks], b: &[Marks]) -> Vec<u64> {
    let logs = [main, a, b].map(<[Marks]>::to_vec);
    let logs: Vec<Log> = (1..).zip(logs).map(|(n, marks)| log(n, marks)).collect();

    derive(&logs, &[])
        .iter()
        .filter(|s| s.writer == writer(1) && s.start == Start::SubagentEnd)
        .map(|s| s.from.get())
        .collect()
}

#[test]
fn a_line_naming_a_call_starts_a_span_once_a_call_of_any_run_continued_the_subagent() {
    let main = [
        calls(1, &["c"]),
        result(starts(None, 2, "c", "a")),
        ends(None, 3, "c"),
    ];
    // Its own call runs on.
    let a = [background(Some("a"), 1, "bash"), reply(Some("a"), 2)];
    let continued = [continues(Some("b"), 1, "m", "a")];

    assert!(subagent_end_spans(&main, &a, &[]).is_empty());
    assert_eq!(subagent_end_spans(&main, &a, &continued), [3]);
}

#[test]
fn a_subagent_s_end_keeps_its_span_once_another_run_continued_a_subagent_of_its_own() {
    let main = [
        calls(1, &["c"]),
        result(starts(None, 2, "c", "a")),
        ends(None, 3, "c"),
        continues(None, 4, "m", "b"),
        observed(false, 1),
    ];
    let a = [
        starts(Some("a"), 1, "g", "b"),
        reply(Some("a"), 2),
        ends(Some("a"), 3, "g"),
        reply(Some("a"), 4),
    ];
    let b = [
        reply(Some("b"), 1),
        message("b", 2),
        within_turn(Some("b"), 3),
    ];

    // Before it, while the turn of `b` runs, and where the harness session
    // ended within that turn.
    for (main_holds, b_holds) in [(3, 1), (4, 2), (4, 3), (5, 3)] {
        assert_eq!(
            subagent_end_spans(&main[..main_holds], &a, &b[..b_holds]),
            [3],
            "{main_holds} and {b_holds} events"
        );
    }
}

#[test]
fn a_line_naming_a_call_starts_a_span_once_the_run_is_over_where_no_claim_is_told_to_be_the_last() {
    let two_runs_continued = [
        calls(1, &["c"]),
        result(starts(None, 2, "c", "a")),
        ends(None, 3, "c"),
        continues(None, 4, "m", "a"),
        ends(None, 5, "m"),
    ];
    let two_calls_started = [
        calls(1, &["c", "d"]),
        result(starts(None, 2, "c", "a")),
        result(starts(None, 3, "d", "a")),
        ends(None, 4, "c"),
        ends(None, 5, "d"),
    ];
    let b = [continues(Some("b"), 1, "n", "a")];
    let a = [
        background(Some("a"), 1, "bash"),
        ends(Some("a"), 2, "bash"),
        reply(Some("a"), 3),
    ];

    for (main, b, over) in [
        (&two_runs_continued, &b[..], [3, 5]),
        (&two_calls_started, &[], [4, 5]),
    ] {
        assert!(subagent_end_spans(main, &a[..2], b).is_empty(), "{main:?}");
        assert_eq!(subagent_end_spans(main, &a, b), over, "{main:?}");
    }
}

#[test]
fn a_subagent_s_end_starts_a_span_whichever_of_two_calls_claims_its_agent_id() {
    let logs = [log(
        1,
        vec![
            calls(1, &["c", "d"]),
            result(starts(None, 2, "c", "a")),
            result(starts(None, 3, "d", "a")),
            ends(None, 4, "c"),
            ends(None, 5, "d"),
        ],
    )];

    assert_eq!(due(&logs, &[]), [], "which run each ends is not told");
    assert_eq!(
        shape(&derive(&logs, &[])),
        [
            (1, 3, "subagent_start", true),
            (4, 4, "subagent_end", true),
            (5, 5, "subagent_end", false),
        ]
    );
}
