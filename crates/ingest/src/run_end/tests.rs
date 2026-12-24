use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use super::*;
use crate::event_marks::{Answer, LinePlace, Turn};
use crate::spans::tests::{log, observed, run, writer};
use crate::spans::{Start, derive};

mod subagent_ends;
mod tracker;

fn at(n: u8, seq: u64) -> Address {
    Address::new(writer(n), Seq::new(seq).unwrap())
}

/// The place of the line `number` in a transcript's first generation.
pub(crate) fn place(number: u64) -> Option<LinePlace> {
    Some(LinePlace {
        generation: 1,
        number,
    })
}

/// `marks` of lines that a transcript's second generation holds.
pub(crate) fn rewritten<const N: usize>(marks: [Marks; N]) -> Vec<Marks> {
    let second = |marks: Marks| Marks {
        line: marks.line.map(|line| LinePlace {
            generation: 2,
            ..line
        }),
        ..marks
    };

    marks.map(second).into()
}

/// The line `number` of the run of `agent`, neither a `user` nor an
/// `assistant` line.
pub(crate) fn line(agent: Option<&str>, number: u64) -> Marks {
    Marks {
        line: place(number),
        run: Some(run(agent)),
        ..Marks::default()
    }
}

/// The line `number` of the run of `agent`, in a turn that runs on.
pub(crate) fn within_turn(agent: Option<&str>, number: u64) -> Marks {
    Marks {
        turn_end: Some(false),
        ..line(agent, number)
    }
}

/// The reply, at `number` of the run of `agent`, that ends its turn.
pub(crate) fn reply(agent: Option<&str>, number: u64) -> Marks {
    Marks {
        turn_end: Some(true),
        ..line(agent, number)
    }
}

/// The message, at `number`, that a tool call sent the subagent `agent`.
pub(crate) fn message(agent: &str, number: u64) -> Marks {
    Marks {
        turn: Some(Turn::Tool),
        ..within_turn(Some(agent), number)
    }
}

/// The line at `number` that makes the `Agent` calls `calls`.
pub(crate) fn calls(number: u64, calls: &[&str]) -> Marks {
    Marks {
        subagent_calls: calls.iter().map(|c| (*c).to_owned()).collect(),
        ..within_turn(None, number)
    }
}

/// The report, at `number` of the run of `by`, that its `Agent` call
/// `call` got of the subagent `agent`.
pub(crate) fn reports(by: Option<&str>, number: u64, call: &str, agent: &str) -> Marks {
    Marks {
        answer: Some(Answer::Report {
            call: call.to_owned(),
            agent: agent.to_owned(),
        }),
        subagent_calls: vec![call.to_owned()],
        ..within_turn(by, number)
    }
}

/// The result, at `number` of the run of `by`, that says its `Agent` call
/// `call` runs the subagent `agent` in the background.
pub(crate) fn starts(by: Option<&str>, number: u64, call: &str, agent: &str) -> Marks {
    Marks {
        subagent_calls: vec![call.to_owned()],
        ..names(by, number, call, agent, false)
    }
}

/// The result, at `number` of the run of `by`, that says its call `call`
/// continued the subagent `agent`.
pub(crate) fn continues(by: Option<&str>, number: u64, call: &str, agent: &str) -> Marks {
    names(by, number, call, agent, true)
}

/// The result, at `number` of the run of `by`, that says its call `call`
/// started the subagent `agent` in the background, or `continued` it.
fn names(by: Option<&str>, number: u64, call: &str, agent: &str, continued: bool) -> Marks {
    Marks {
        answer: Some(Answer::Started {
            call: call.to_owned(),
            agent: agent.to_owned(),
            continued,
        }),
        ..within_turn(by, number)
    }
}

/// The result, at `number` of the run of `agent`, that says its call
/// `call` runs in the background.
pub(crate) fn background(agent: Option<&str>, number: u64, call: &str) -> Marks {
    Marks {
        answer: Some(Answer::Background {
            call: call.to_owned(),
        }),
        ..within_turn(agent, number)
    }
}

/// The background-end line, at `number` of the run of `agent`, that names
/// the call `call`.
pub(crate) fn ends(agent: Option<&str>, number: u64, call: &str) -> Marks {
    Marks {
        ended_call: Some(call.to_owned()),
        ..within_turn(agent, number)
    }
}

/// `marks`, naming no run.
fn unnamed(marks: Marks) -> Marks {
    Marks { run: None, ..marks }
}

/// `marks`, of the harness session `harness_session` instead.
fn within(harness_session: &str, mut marks: Marks) -> Marks {
    if let Some(run) = &mut marks.run {
        run.harness_session = harness_session.to_owned();
    }
    if let Some(observed) = &mut marks.harness_session_observed {
        observed.harness_session = harness_session.to_owned();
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
fn a_continued_subagent_s_spans_are_the_same_read_live_or_late() {
    let main = [
        reports(None, 1, "c", "a"),
        continues(None, 2, "m", "a"),
        ends(None, 3, "m"),
    ];
    let a = [reply(Some("a"), 1), message("a", 2), reply(Some("a"), 3)];
    let read = |main: &[Marks], a: &[Marks]| [log(1, main.to_vec()), log(2, a.to_vec())];
    let whole = read(&main, &a);
    // Live, the report is read before the run goes on, so that end is
    // recorded too; late, only the last one is.
    let mut live = due(&read(&main[..1], &a[..1]), &[]);
    live.extend(due(&whole, &live));
    let late = due(&whole, &[]);
    assert_eq!((live.len(), late.len()), (2, 1));

    let spans = derive(&whole, &late);

    assert_eq!(derive(&whole, &live), spans);
    let of_a: Vec<_> = spans
        .iter()
        .filter(|s| s.writer == writer(2))
        .map(|s| (s.from.get(), s.to.get(), s.start, s.closed))
        .collect();
    assert_eq!(
        of_a,
        [(1, 1, Start::Writer, true), (2, 3, Start::ToolTurn, true)]
    );
}

#[test]
fn a_writer_that_leaves_a_run_leaves_its_last_event_to_another() {
    let mut index = Index::of(&[
        log(1, vec![line(None, 1), observed(false, 2)]),
        log(2, vec![line(None, 2)]),
        log(3, vec![line(Some("r"), 1)]),
    ]);
    let harness_sessions = BTreeSet::from(["s".to_owned()]);
    let lasts = |index: &Index| -> Vec<Address> {
        let due = index.due(&harness_sessions, &Ends::default()).0;
        due.iter().map(|(_, end)| end.last).collect()
    };
    assert_eq!(lasts(&index), [at(2, 1), at(3, 1)]);
    index.settle(&harness_sessions, &BTreeMap::new());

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

/// A line of the harness session `harness_session`.
fn of(harness_session: &str, agent: Option<&str>, number: u64) -> Marks {
    within(harness_session, line(agent, number))
}

/// The logs of the main run of a harness session whose subagents end in
/// every way, in two writers: `parinn ingest` took the lines 13, 17 and
/// 18 of the transcript that a server reads.
fn main_run() -> [Log; 2] {
    let stopped = Marks {
        subagent_calls: Vec::new(),
        ..starts(None, 14, "p1", "p")
    };
    let served = vec![
        observed(true, 1),
        reports(None, 2, "r", "f"),
        starts(None, 3, "c", "b"),
        // Interim, as a call of `b` still runs; so is line 7 for `f`.
        ends(None, 4, "c"),
        ends(None, 5, "c"),
        continues(None, 6, "m", "f"),
        ends(None, 7, "m"),
        ends(None, 8, "m"),
        // Two calls claim `d`, and `b` continues `h`.
        reports(None, 9, "x", "d"),
        reports(None, 10, "y", "d"),
        starts(None, 11, "h1", "h"),
        ends(None, 12, "h1"),
        stopped,
        ends(None, 15, "p1"),
        starts(None, 16, "q1", "q"),
        ends(None, 19, "q2"),
        // The line naming a call of `w` reaches this run, not `w`.
        starts(None, 20, "w1", "w"),
        ends(None, 21, "w1"),
        ends(None, 22, "sleep"),
        // This run and `b` each continue `k`.
        starts(None, 23, "k1", "k"),
        ends(None, 24, "k1"),
        continues(None, 25, "k2", "k"),
        ends(None, 26, "k2"),
        // The other writer holds the line 18 that continued `q` before.
        continues(None, 27, "q3", "q"),
        ends(None, 28, "q3"),
        // `v` started `y`, which this run continues once `v` ended.
        starts(None, 29, "v1", "v"),
        ends(None, 30, "v1"),
        continues(None, 31, "y2", "y"),
        observed(false, 2),
        line(None, 32),
    ];
    let ingested = vec![
        calls(13, &["p1"]),
        ends(None, 17, "q1"),
        continues(None, 18, "q2", "q"),
    ];

    [log(1, served), log(2, ingested)]
}

/// The logs of its subagents' runs.
fn subagents() -> [Log; 12] {
    let [b, d, e, f, h, k, p, q, v, w, x, y] =
        ["b", "d", "e", "f", "h", "k", "p", "q", "v", "w", "x", "y"].map(Some);
    let runs = [
        // Its background call ends before its last turn does, and it
        // continues `h`, then `k`.
        vec![
            background(b, 1, "bash"),
            reply(b, 2),
            ends(b, 3, "bash"),
            within_turn(b, 4),
            continues(b, 5, "h2", "h"),
            reply(b, 6),
            ends(b, 7, "h2"),
            continues(b, 8, "k3", "k"),
            ends(b, 9, "k3"),
            reply(b, 10),
        ],
        vec![
            reply(f, 1),
            message("f", 2),
            background(f, 3, "tail"),
            starts(f, 4, "g", "e"),
            reply(f, 5),
            ends(f, 6, "tail"),
            // Interim, as `e` works on after it.
            ends(f, 7, "g"),
            reply(f, 8),
            ends(f, 9, "g"),
            reply(f, 10),
        ],
        vec![
            background(e, 1, "dev"),
            reply(e, 2),
            ends(e, 3, "dev"),
            within_turn(e, 4),
            reply(e, 5),
        ],
        vec![reply(h, 1), message("h", 2), reply(h, 3)],
        vec![reply(k, 1), message("k", 2), reply(k, 3)],
        vec![
            reply(q, 1),
            message("q", 2),
            starts(q, 3, "x1", "x"),
            ends(q, 4, "x1"),
            reply(q, 5),
            message("q", 6),
            reply(q, 7),
        ],
        // Its one reply comes before the first line naming its run.
        vec![unnamed(reply(x, 1)), line(x, 2)],
        vec![reply(d, 1)],
        // Stopped within a turn.
        vec![within_turn(p, 1)],
        vec![background(w, 1, "sleep"), reply(w, 2)],
        vec![
            starts(v, 1, "y1", "y"),
            reply(v, 2),
            ends(v, 3, "y1"),
            reply(v, 4),
        ],
        // Stopped within the turn that continued it.
        vec![reply(y, 1), message("y", 2), within_turn(y, 3)],
    ];
    let mut writers = 3..;

    runs.map(|marks| log(writers.next().unwrap(), marks))
}

/// Logs with every way a run ends, in four harness sessions.
fn every_way() -> Vec<Log> {
    let in_u = |start, order| within("u", observed(start, order));
    let in_w = |marks: Vec<Marks>| marks.into_iter().map(|m| within("w", m)).collect();
    let a = Some("a");
    let others = [
        vec![of("t", None, 1), within("t", observed(false, 3))],
        // A writer whose lines move from one run to another.
        vec![line(Some("m1"), 1), line(Some("m2"), 2), of("t", None, 3)],
        // A harness session that ended twice, as the logs of two writers
        // observe, one before its lines name a run and then move on.
        vec![of("u", None, 1), in_u(true, 6), in_u(false, 7)],
        vec![in_u(false, 5), of("u", None, 2), of("u", Some("z"), 3)],
        vec![of("u", Some("r"), 1)],
        // Two transcripts, each rewritten from its second line on once
        // their harness session had ended, and read then by another writer.
        in_w(vec![
            starts(None, 1, "c", "a"),
            ends(None, 2, "c"),
            continues(None, 3, "m", "a"),
            ends(None, 4, "m"),
            observed(false, 1),
        ]),
        in_w(
            [
                rewritten([continues(None, 2, "n", "a"), ends(None, 3, "n")]),
                vec![observed(true, 2), observed(false, 3)],
            ]
            .concat(),
        ),
        in_w(vec![reply(a, 1), message("a", 2), within_turn(a, 3)]),
        in_w(rewritten([message("a", 2), reply(a, 3)])),
    ];
    let others = (15..).zip(others).map(|(n, marks)| log(n, marks));

    main_run()
        .into_iter()
        .chain(subagents())
        .chain(others)
        .collect()
}

#[test]
fn taking_events_in_as_they_arrive_ends_what_a_read_from_scratch_ends() {
    let logs = every_way();
    let harness_sessions = BTreeSet::from(["s", "t", "u", "w"].map(str::to_owned));
    let mut subagents_ended = 0;
    // A small generator, so each arrival order is the same on every run.
    let mut state = 7_u64;
    let mut next = move |n: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        usize::try_from(state >> 33).unwrap() % n
    };
    for order in 0..100 {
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
        let events: usize = logs.iter().map(|l| l.events.len()).sum();
        for _ in 0..events + 2 {
            // Some polls gain one event, others several.
            for _ in 0..=next(3) {
                // A log is as likely as it has events left, so a short one
                // may come last.
                let left: Vec<usize> = (0..logs.len())
                    .flat_map(|i| vec![i; logs[i].events.len() - held[i].events.len()])
                    .collect();
                let Some(&i) = left.get(next(left.len().max(1))) else {
                    break;
                };
                let (seq, marks) = &logs[i].events[held[i].events.len()];
                held[i].events.push((*seq, marks.clone()));
                index.take(logs[i].writer, *seq, marks.clone());
            }

            let got = index.due(&harness_sessions, &ends).0;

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
            index.settle(&harness_sessions, &waiting);
        }
        assert_eq!(held, logs, "every event arrived");
        assert_eq!(due(&logs, &recorded), [], "order {order}: each run ended");
        subagents_ended += recorded.iter().filter(|e| e.ended_by.is_some()).count();
    }

    assert!(subagents_ended > 900, "{subagents_ended}");
}
