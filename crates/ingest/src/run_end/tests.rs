use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use super::*;
use crate::event_marks::{Answer, Turn, instant};
use crate::spans::tests::{log, observed, run, writer};
use crate::spans::{Start, derive};

mod tracker;

fn at(n: u8, seq: u64) -> Address {
    Address::new(writer(n), Seq::new(seq).unwrap())
}

/// The line `number` of the run of `agent`, stamped that many seconds
/// into a minute.
pub(crate) fn line(agent: Option<&str>, number: u64) -> Marks {
    Marks {
        line: Some(number),
        run: Some(run(agent)),
        at: instant(&format!("2026-01-01T00:00:{number:02}Z")),
        ..Marks::default()
    }
}

fn answer(number: u64, answer: Answer) -> Marks {
    made(Marks {
        answer: Some(answer),
        ..line(None, number)
    })
}

/// `marks` with the call its result answers made by an `Agent` tool
/// call, unless it continues the subagent (REC-02).
fn made(mut marks: Marks) -> Marks {
    if let Some(
        Answer::Report { call, .. }
        | Answer::Started {
            call,
            continued: false,
            ..
        },
    ) = &marks.answer
    {
        marks.subagent_calls.push(call.clone());
    }
    marks
}

fn started(number: u64, call: &str, continued: bool) -> Marks {
    answer(
        number,
        Answer::Started {
            call: call.to_owned(),
            agent: "a".to_owned(),
            continued,
        },
    )
}

/// The result, at `number` of the run of `agent`, that says its call
/// `call` runs in the background.
pub(crate) fn background(agent: Option<&str>, number: u64, call: &str) -> Marks {
    Marks {
        answer: Some(Answer::Background {
            call: call.to_owned(),
        }),
        ..line(agent, number)
    }
}

/// The background-end line, at `number`, of the call `call` in the run
/// of `agent`.
pub(crate) fn ends(agent: Option<&str>, number: u64, call: &str) -> Marks {
    Marks {
        ended_call: Some(call.to_owned()),
        ..line(agent, number)
    }
}

/// `marks` of a start or end observation, of the harness session
/// `session` instead.
fn observed_of(session: &str, mut marks: Marks) -> Marks {
    if let Some(observed) = &mut marks.harness_session_observed {
        observed.harness_session = session.to_owned();
    }
    marks
}

fn end(last: Address, cause: Cause, ended_by: Option<Address>) -> RunEnd {
    RunEnd {
        last,
        cause,
        ended_by,
    }
}

#[test]
fn a_run_end_reads_back_what_it_records() {
    for cause in [
        Cause::SubagentResult,
        Cause::BackgroundEnd,
        Cause::HarnessSessionEnd,
    ] {
        for ended_by in [None, Some(at(2, 4))] {
            let recorded = end(at(1, 3), cause, ended_by);
            assert_eq!(RunEnd::parse(&recorded.content()), Ok(recorded));
        }
    }
    for (unread, field) in [
        (json!({}), "last"),
        (
            json!({"last": at(1, 1).to_string(), "cause": "background_end", "ended_by": "x"}),
            "ended_by",
        ),
        (json!({"last": "x", "cause": "background_end"}), "last"),
        (json!({"last": at(1, 1).to_string(), "cause": "x"}), "cause"),
        (json!({"last": at(1, 1).to_string()}), "cause"),
    ] {
        assert_eq!(RunEnd::parse(&unread), Err(Unread(field)), "{unread}");
    }
    assert_eq!(
        Unread("cause").to_string(),
        "the run end's cause does not read"
    );
}

#[test]
fn a_foreground_subagent_s_run_ends_at_its_report_once() {
    let report = answer(
        2,
        Answer::Report {
            call: "r".to_owned(),
            agent: "a".to_owned(),
        },
    );
    let logs = [
        log(1, vec![line(None, 1), report]),
        log(2, vec![line(Some("a"), 1), line(Some("a"), 2)]),
    ];

    let due = due(&logs, &[]);

    let want = end(at(2, 2), Cause::SubagentResult, Some(at(1, 2)));
    assert_eq!(due, [want]);
    assert_eq!(super::due(&logs, &due), []);
}

#[test]
fn an_interim_background_end_line_ends_nothing() {
    // The subagent runs a call in the background when its parent's first
    // background-end line comes; its second comes after that call's.
    let child = vec![
        line(Some("a"), 1),
        background(Some("a"), 3, "bash"),
        ends(Some("a"), 6, "bash"),
    ];
    let interim = [
        log(1, vec![started(2, "c", false), ends(None, 4, "c")]),
        log(2, child.clone()),
    ];
    let last = [
        log(
            1,
            vec![
                started(2, "c", false),
                ends(None, 4, "c"),
                ends(None, 8, "c"),
            ],
        ),
        log(2, child),
    ];

    assert_eq!(due(&interim, &[]), []);
    assert_eq!(
        due(&last, &[]),
        [end(at(2, 3), Cause::BackgroundEnd, Some(at(1, 3)))]
    );
}

#[test]
fn a_call_still_run_by_a_run_below_keeps_the_run_open() {
    let grandchild = made(Marks {
        answer: Some(Answer::Started {
            call: "g".to_owned(),
            agent: "b".to_owned(),
            continued: false,
        }),
        ..line(Some("a"), 3)
    });
    let logs = [
        log(1, vec![started(1, "c", false), ends(None, 5, "c")]),
        log(2, vec![line(Some("a"), 2), grandchild]),
        log(3, vec![background(Some("b"), 4, "bash")]),
    ];

    assert_eq!(due(&logs, &[]), []);
}

#[test]
fn a_continued_run_ends_at_the_line_that_ends_its_continuation() {
    let report = answer(
        2,
        Answer::Report {
            call: "r".to_owned(),
            agent: "a".to_owned(),
        },
    );
    let continued = started(3, "m", true);
    let child = vec![line(Some("a"), 1), line(Some("a"), 4)];
    let running = [
        log(1, vec![report.clone(), continued.clone()]),
        log(2, child.clone()),
    ];
    let done = [
        log(1, vec![report, continued, ends(None, 5, "m")]),
        log(2, child),
    ];

    assert_eq!(due(&running, &[]), []);
    assert_eq!(
        due(&done, &[]),
        [end(at(2, 2), Cause::BackgroundEnd, Some(at(1, 3)))]
    );
}

#[test]
fn a_continued_subagent_s_spans_are_the_same_read_live_or_late() {
    let message = Marks {
        turn: Some(Turn::Tool),
        ..line(Some("a"), 4)
    };
    let parent = [reports(2, "c"), started(3, "m", true), ends(None, 6, "m")];
    let child = [line(Some("a"), 1), message, line(Some("a"), 5)];
    let read =
        |parent: &[Marks], child: &[Marks]| [log(1, parent.to_vec()), log(2, child.to_vec())];
    let whole = read(&parent, &child);
    // Live, the report is read before the run goes on, so that end is
    // recorded too; late, only the last one is.
    let mut live = due(&read(&parent[..1], &child[..1]), &[]);
    live.extend(due(&whole, &live));
    let late = due(&whole, &[]);
    assert_eq!((live.len(), late.len()), (2, 1));

    let spans = derive(&whole, &late);

    assert_eq!(derive(&whole, &live), spans);
    let subagent_s: Vec<_> = spans
        .iter()
        .filter(|s| s.writer == writer(2))
        .map(|s| (s.from.get(), s.to.get(), s.start, s.closed))
        .collect();
    assert_eq!(
        subagent_s,
        [(1, 1, Start::Writer, true), (2, 3, Start::ToolTurn, true)]
    );
}

/// `marks` of a line stamped with one instant, whatever its number.
fn at_once(marks: Marks) -> Marks {
    Marks {
        at: instant("2026-01-01T00:00:30Z"),
        ..marks
    }
}

/// The run end of the subagent `a`, whose last event is `last` of its
/// own log, at the background-end line at `line` of its parent's.
fn ended_in_background(last: u64, line: u64) -> RunEnd {
    end(at(2, last), Cause::BackgroundEnd, Some(at(1, line)))
}

#[test]
fn a_call_answered_at_a_background_end_line_s_instant_runs_at_it_from_an_earlier_line() {
    let parent = log(1, vec![started(1, "c", false), at_once(ends(None, 5, "c"))]);
    let answered = |number| {
        let call = at_once(background(Some("a"), number, "bash"));
        [parent.clone(), log(2, vec![call])]
    };

    assert_eq!(due(&answered(4), &[]), []);
    assert_eq!(due(&answered(6), &[]), [ended_in_background(1, 2)]);
    // Of two lines of one number, the later address is the later line.
    let ran = at(2, 1) < at(1, 2);
    assert_eq!(due(&answered(5), &[]).is_empty(), ran);
}

#[test]
fn a_call_ended_at_a_background_end_line_s_instant_runs_at_it_unless_on_an_earlier_line() {
    let parent = log(1, vec![started(1, "c", false), at_once(ends(None, 5, "c"))]);
    let ended = |number| {
        let end = at_once(ends(Some("a"), number, "bash"));
        [
            parent.clone(),
            log(2, vec![background(Some("a"), 2, "bash"), end]),
        ]
    };

    assert_eq!(due(&ended(4), &[]), [ended_in_background(2, 2)]);
    assert_eq!(due(&ended(6), &[]), []);
}

#[test]
fn a_background_end_line_with_no_timestamp_orders_before_every_line_that_has_one() {
    let unstamped = |call| Marks {
        at: None,
        ..ends(None, 5, call)
    };
    // The subagent's call was answered after it, so none ran at it.
    let answered = [
        log(1, vec![started(1, "c", false), unstamped("c")]),
        log(2, vec![background(Some("a"), 2, "bash")]),
    ];
    // The continuation follows it, so the run went on.
    let continued = [
        log(1, vec![started(1, "m", true), unstamped("m")]),
        log(2, vec![line(Some("a"), 2)]),
    ];

    assert_eq!(due(&answered, &[]), [ended_in_background(1, 2)]);
    assert_eq!(due(&continued, &[]), []);
}

/// The report, at `number`, the `Agent` call `call` got of the run `a`.
fn reports(number: u64, call: &str) -> Marks {
    answer(
        number,
        Answer::Report {
            call: call.to_owned(),
            agent: "a".to_owned(),
        },
    )
}

#[test]
fn an_agent_id_two_calls_claim_is_ended_by_neither() {
    let child = vec![line(Some("a"), 1)];
    let background = [
        log(
            1,
            vec![
                started(2, "c", false),
                started(3, "d", false),
                ends(None, 4, "c"),
                ends(None, 5, "d"),
            ],
        ),
        log(2, child.clone()),
    ];
    let foreground = [
        log(1, vec![reports(2, "c"), reports(3, "d")]),
        log(2, child),
    ];

    assert_eq!(due(&background, &[]), []);
    assert_eq!(due(&foreground, &[]), []);
}

#[test]
fn one_call_s_result_read_twice_is_one_claim() {
    // As a rewritten transcript holds it.
    let rewritten = [
        log(1, vec![reports(2, "c"), reports(3, "c")]),
        log(2, vec![line(Some("a"), 1)]),
    ];

    assert_eq!(
        due(&rewritten, &[]),
        [end(at(2, 1), Cause::SubagentResult, Some(at(1, 2)))]
    );
}

#[test]
fn a_continuation_is_a_second_claim_so_the_first_call_ends_nothing_after_it() {
    let logs = [
        log(
            1,
            vec![
                started(2, "c", false),
                started(3, "m", true),
                ends(None, 4, "c"),
            ],
        ),
        log(2, vec![line(Some("a"), 1)]),
    ];

    assert_eq!(due(&logs, &[]), []);
}

#[test]
fn a_continuation_ends_a_run_whatever_claimed_its_agent_id() {
    let logs = [
        log(
            1,
            vec![
                reports(2, "c"),
                reports(3, "d"),
                started(4, "m", true),
                ends(None, 5, "m"),
            ],
        ),
        log(2, vec![line(Some("a"), 1)]),
    ];

    assert_eq!(
        due(&logs, &[]),
        [end(at(2, 1), Cause::BackgroundEnd, Some(at(1, 4)))]
    );
}

#[test]
fn a_line_that_ended_a_run_does_not_end_it_again_once_the_run_gains_a_line() {
    let parent = log(1, vec![line(None, 1), reports(2, "c")]);
    let before = [parent.clone(), log(2, vec![line(Some("a"), 1)])];
    let after = [parent, log(2, vec![line(Some("a"), 1), line(Some("a"), 3)])];
    let recorded = due(&before, &[]);
    assert_eq!(recorded.len(), 1);

    assert_eq!(due(&after, &recorded), []);
}

#[test]
fn a_writer_that_leaves_a_run_leaves_its_last_event_to_another() {
    let mut index = Index::of(&[
        log(1, vec![line(None, 1), observed(false, 2)]),
        log(2, vec![line(None, 2)]),
        log(3, vec![line(Some("r"), 1)]),
    ]);
    let session = BTreeSet::from(["s".to_owned()]);
    let lasts = |index: &Index| -> Vec<Address> {
        let due = index.due(&session, &Ends::default()).0;
        due.iter().map(|(_, end)| end.last).collect()
    };
    assert_eq!(lasts(&index), [at(2, 1), at(3, 1)]);
    index.settle(&session, &BTreeMap::new());

    index.take(writer(2), Seq::new(2).unwrap(), line(Some("z"), 3));

    assert_eq!(lasts(&index), [at(1, 2), at(2, 2)]);
}

#[test]
fn a_harness_session_has_ended_once_its_latest_end_follows_each_start_in_hook_order() {
    // The writer whose lines come first observes the later start and
    // end, as one resumed with no line since does.
    let first = |more: &[Marks]| {
        let start = [observed(true, 1), line(None, 1), observed(true, 4)];
        log(1, [&start, more].concat())
    };
    let second = || log(2, vec![line(None, 2), observed(false, 3)]);
    let ended = [end(at(2, 2), Cause::HarnessSessionEnd, None)];

    assert_eq!(due(&[first(&[]), second()], &[]), []);
    let went_on = observed(false, 5);
    assert_eq!(due(&[first(&[went_on]), second()], &[]), ended);
}

#[test]
fn a_start_with_no_hook_order_follows_every_end_and_an_end_with_none_ends_nothing() {
    let unordered = |start| {
        let mut marks = observed(start, 0);
        if let Some(observed) = &mut marks.harness_session_observed {
            observed.hook_order = None;
        }
        marks
    };
    let logs = |observed: Vec<Marks>| [log(1, [vec![line(None, 1)], observed].concat())];

    for open in [
        vec![unordered(true), observed(false, 2)],
        vec![observed(true, 1), unordered(false)],
        vec![unordered(false)],
    ] {
        assert_eq!(due(&logs(open.clone()), &[]), [], "{open:?}");
    }
}

#[test]
fn an_observation_is_of_the_harness_session_it_names_whatever_log_holds_it() {
    let end_of_s = observed(false, 2);
    // No line of the first log names a run yet; the second is `t`'s.
    for elsewhere in [
        log(1, vec![end_of_s.clone()]),
        log(1, vec![of("t", None, 1), end_of_s]),
    ] {
        let logs = [elsewhere, log(2, vec![line(None, 1)])];

        let ended = [end(at(2, 1), Cause::HarnessSessionEnd, None)];
        assert_eq!(due(&logs, &[]), ended, "{logs:?}");
    }
}

#[test]
fn a_continuing_call_keeps_no_run_from_ending() {
    let continues = Marks {
        answer: Some(Answer::Started {
            call: "m".to_owned(),
            agent: "y".to_owned(),
            continued: true,
        }),
        ..line(Some("a"), 2)
    };
    let logs = [
        log(1, vec![started(1, "c", false), ends(None, 5, "c")]),
        log(2, vec![continues]),
    ];

    assert_eq!(
        due(&logs, &[]),
        [end(at(2, 1), Cause::BackgroundEnd, Some(at(1, 2)))]
    );
}

#[test]
fn a_harness_session_s_end_ends_each_of_its_runs_still_open() {
    let logs = [
        log(1, vec![line(None, 1), observed(false, 1)]),
        log(2, vec![line(Some("a"), 1)]),
    ];

    assert_eq!(
        due(&logs, &[]),
        [
            end(at(1, 2), Cause::HarnessSessionEnd, None),
            end(at(2, 1), Cause::HarnessSessionEnd, None),
        ]
    );
}

#[test]
fn a_recorded_harness_session_end_is_not_recorded_again() {
    let logs = [log(1, vec![line(None, 1), observed(false, 1)])];

    let due = due(&logs, &[]);

    assert_eq!(due.len(), 1);
    assert_eq!(super::due(&logs, &due), []);
}

#[test]
fn a_background_end_line_read_before_its_writer_names_a_run_still_ends_its_run() {
    let unnamed = Marks {
        run: None,
        ..ends(None, 1, "c")
    };
    let logs = [
        log(1, vec![unnamed, started(2, "c", false)]),
        log(2, vec![line(Some("a"), 1)]),
    ];

    assert_eq!(
        due(&logs, &[]),
        [end(at(2, 1), Cause::BackgroundEnd, Some(at(1, 1)))]
    );
}

#[test]
fn a_writer_whose_lines_name_no_run_ends_nothing() {
    assert_eq!(due(&[log(1, vec![observed(false, 1)])], &[]), []);
}

#[test]
fn a_run_ends_at_the_writer_holding_its_latest_line_whatever_the_writers_order() {
    let mut logs = [
        log(1, vec![line(None, 2), observed(false, 1)]),
        log(2, vec![line(None, 1)]),
    ];
    let want = [end(at(1, 2), Cause::HarnessSessionEnd, None)];

    assert_eq!(due(&logs, &[]), want);
    logs.reverse();
    assert_eq!(due(&logs, &[]), want);
}

#[test]
fn subagent_claims_that_form_a_cycle_are_looked_at_once() {
    // `a` reports `b`, whose log holds a continuation of `a` that ended.
    let report = made(Marks {
        answer: Some(Answer::Report {
            call: "r".to_owned(),
            agent: "b".to_owned(),
        }),
        ..line(Some("a"), 1)
    });
    let back = Marks {
        answer: Some(Answer::Started {
            call: "m".to_owned(),
            agent: "a".to_owned(),
            continued: true,
        }),
        ..line(Some("b"), 2)
    };
    let logs = [
        log(1, vec![started(1, "c", false), ends(None, 5, "c")]),
        log(2, vec![report]),
        log(3, vec![back, ends(Some("b"), 3, "m")]),
    ];

    let due = due(&logs, &[]);

    // `b`'s own report, in `a`'s log, ends it: one end for each run. `b`
    // continues `a`, so only the continuing call's line ends `a`.
    let a = end(at(2, 1), Cause::BackgroundEnd, Some(at(3, 2)));
    let b = end(at(3, 2), Cause::SubagentResult, Some(at(2, 1)));
    assert_eq!(due, [a, b]);
}

/// A line of the harness session `session`.
fn of(session: &str, agent: Option<&str>, number: u64) -> Marks {
    Marks {
        run: Some(RunKey {
            agent_id: agent.map(str::to_owned),
            harness_session: session.to_owned(),
        }),
        ..line(None, number)
    }
}

/// Logs with every way a run ends, in three harness sessions.
fn every_way() -> Vec<Log> {
    let started = |number, call: &str, agent: &str, continued| {
        answer(
            number,
            Answer::Started {
                call: call.to_owned(),
                agent: agent.to_owned(),
                continued,
            },
        )
    };
    let report = |number, call: &str, agent: &str| {
        answer(
            number,
            Answer::Report {
                call: call.to_owned(),
                agent: agent.to_owned(),
            },
        )
    };
    let other = |number| Marks {
        run: Some(RunKey {
            agent_id: None,
            harness_session: "t".to_owned(),
        }),
        ..line(None, number)
    };
    let in_u = |start, order| observed_of("u", observed(start, order));
    let parent = vec![
        observed(true, 1),
        report(2, "r", "f"),
        started(3, "c", "b", false),
        ends(None, 5, "c"),
        ends(None, 9, "c"),
        started(10, "m", "f", true),
        ends(None, 11, "m"),
        ends(None, 15, "m"),
        report(16, "x", "d"),
        report(17, "y", "d"),
        observed(false, 2),
        line(None, 30),
    ];
    let child = vec![
        line(Some("b"), 4),
        background(Some("b"), 4, "bash"),
        ends(Some("b"), 7, "bash"),
        line(Some("b"), 8),
    ];
    let continued = vec![
        line(Some("f"), 1),
        background(Some("f"), 10, "tail"),
        ends(Some("f"), 13, "tail"),
        started(14, "g", "e", false),
    ];
    let grandchild = vec![line(Some("e"), 14), ends(Some("e"), 18, "g")];

    vec![
        log(1, parent),
        log(2, child),
        log(3, continued),
        log(4, grandchild),
        log(5, vec![line(Some("d"), 12)]),
        log(6, vec![other(1), observed_of("t", observed(false, 3))]),
        // A writer whose lines move from one run to another.
        log(7, vec![line(Some("m1"), 1), line(Some("m2"), 2), other(3)]),
        // A harness session that ended twice, as the logs of two writers
        // observe, one before its lines name a run and then move on.
        log(8, vec![of("u", None, 1), in_u(true, 6), in_u(false, 7)]),
        log(
            9,
            vec![in_u(false, 5), of("u", None, 2), of("u", Some("z"), 3)],
        ),
        log(10, vec![of("u", Some("r"), 1)]),
    ]
}

#[test]
fn taking_events_in_as_they_arrive_ends_what_a_read_from_scratch_ends() {
    let logs = every_way();
    let sessions = BTreeSet::from(["s", "t", "u"].map(str::to_owned));
    let mut ended = 0;
    // A small generator, so each arrival order is the same on every run.
    let mut state = 7_u64;
    let mut next = move |n: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        usize::try_from(state >> 33).unwrap() % n
    };
    for order in 0..300 {
        let mut index = Index::default();
        let mut ends = Ends::default();
        let mut recorded = Vec::new();
        let mut waiting = BTreeMap::new();
        let mut held: Vec<Log> = logs
            .iter()
            .map(|l| Log {
                writer: l.writer,
                events: Vec::new(),
            })
            .collect();
        while held
            .iter()
            .zip(&logs)
            .any(|(h, l)| h.events.len() < l.events.len())
        {
            // Some polls gain one event, others several.
            for _ in 0..=next(3) {
                let left: Vec<usize> = (0..logs.len())
                    .filter(|&i| held[i].events.len() < logs[i].events.len())
                    .collect();
                let Some(&i) = left.get(next(left.len().max(1))) else {
                    break;
                };
                let (seq, marks) = &logs[i].events[held[i].events.len()];
                held[i].events.push((*seq, marks.clone()));
                index.take(logs[i].writer, *seq, marks.clone());
            }

            let got = index.due(&sessions, &ends).0;

            let found: Vec<RunEnd> = got.iter().map(|(_, end)| *end).collect();
            assert_eq!(found, due(&held, &recorded), "order {order}: {held:?}");
            // As the tracker does: one found again is recorded, the
            // others wait.
            let (again, first): (Vec<_>, Vec<_>) = got
                .into_iter()
                .partition(|(run, end)| waiting.get(run) == Some(end));
            for (_, end) in again {
                ends.add(end);
                recorded.push(end);
            }
            waiting = first.into_iter().collect();
            index.settle(&sessions, &waiting);
        }
        ended += recorded.len();
    }

    assert!(ended > 1_000, "{ended}");
}

/// The line at `number` that makes the `Agent` calls `calls`.
pub(crate) fn calls(number: u64, calls: &[&str]) -> Marks {
    Marks {
        subagent_calls: calls.iter().map(|c| (*c).to_owned()).collect(),
        ..line(None, number)
    }
}

#[test]
fn only_an_agent_call_s_result_reports_or_starts_a_subagent() {
    let report = || Marks {
        answer: Some(Answer::Report {
            call: "r".to_owned(),
            agent: "a".to_owned(),
        }),
        ..line(None, 2)
    };
    let child = || log(2, vec![line(Some("a"), 1)]);
    // Another tool's result naming the agent id says nothing of it.
    assert_eq!(due(&[log(1, vec![report()]), child()], &[]), []);
    let other = Marks {
        answer: Some(Answer::Started {
            call: "c".to_owned(),
            agent: "a".to_owned(),
            continued: false,
        }),
        ..line(None, 2)
    };
    let started_by_other = log(1, vec![other, ends(None, 3, "c")]);
    assert_eq!(due(&[started_by_other, child()], &[]), []);
    // Nor is it a second claim on a real one.
    let real = log(1, vec![calls(1, &["c"]), started(3, "c", false), report()]);
    let real = [real, log(3, vec![ends(None, 4, "c")]), child()];
    let want = end(at(2, 1), Cause::BackgroundEnd, Some(at(3, 1)));
    assert_eq!(due(&real, &[]), [want]);
}

#[test]
fn a_call_line_read_after_its_result_still_makes_it_a_report() {
    let report = Marks {
        answer: Some(Answer::Report {
            call: "r".to_owned(),
            agent: "a".to_owned(),
        }),
        ..line(None, 2)
    };
    // The result's writer is read first, as a writer's id may order.
    let logs = [
        log(1, vec![report]),
        log(2, vec![line(Some("a"), 1)]),
        log(3, vec![calls(1, &["r"])]),
    ];

    assert_eq!(
        due(&logs, &[]),
        [end(at(2, 1), Cause::SubagentResult, Some(at(1, 1)))]
    );
}

#[test]
fn a_call_s_background_end_is_the_later_instant_whatever_its_stamp_s_form() {
    // As text `12:00:00+02:00` follows `10:30:00Z`; as instants it
    // comes half an hour before it.
    let stamped = |marks: Marks, stamp: &str| Marks {
        at: instant(stamp),
        ..marks
    };
    let logs = [
        log(
            1,
            vec![
                started(2, "c", false),
                stamped(ends(None, 4, "c"), "2026-01-01T10:30:00Z"),
                stamped(ends(None, 3, "c"), "2026-01-01T12:00:00+02:00"),
            ],
        ),
        log(2, vec![line(Some("a"), 1)]),
    ];

    assert_eq!(
        due(&logs, &[]),
        [end(at(2, 1), Cause::BackgroundEnd, Some(at(1, 2)))]
    );
}
