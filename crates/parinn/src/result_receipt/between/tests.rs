//! REC-29's rules, each from the scenario row it decides.

use super::*;

fn w(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn seq(n: u64) -> Seq {
    Seq::new(n).unwrap()
}

/// A call `id` made at `called` and answered at `answered`.
fn call(id: &str, called: u64, answered: Option<u64>) -> CallInterval {
    CallInterval {
        tool_use_id: id.to_owned(),
        called: seq(called),
        answered: answered.map(seq),
        background: false,
    }
}

/// A call `id` run in the background, made at `called`.
fn background(id: &str, called: u64) -> CallInterval {
    CallInterval {
        background: true,
        ..call(id, called, Some(called + 1))
    }
}

fn main_run(session: &str) -> RunId {
    (session.to_owned(), None)
}

fn sub_run(session: &str, agent: &str) -> RunId {
    (session.to_owned(), Some(agent.to_owned()))
}

fn digest(d: &str, key: &str) -> WorktreeDigest {
    WorktreeDigest {
        digest: d.to_owned(),
        key: key.to_owned(),
    }
}

/// The check's call: made at 10, answered at 11, in writer 1.
fn check_call() -> CallInterval {
    call("check", 10, Some(11))
}

/// A record whose check runs in `s`'s main run in writer 1, its matches
/// at hook orders 10 and 20 in the worktree digest "d" under key "k".
fn with_check() -> Record {
    let mut record = Record::default();
    record.runs.insert(
        main_run("s"),
        Run {
            calls: BTreeMap::from([(w(1), vec![check_call()])]),
            parent: Parent::None,
            continued: false,
        },
    );
    record.sessions.insert(
        "s".to_owned(),
        Session {
            starts: vec![(Some(1), Some(digest("d", "k")))],
            ends: vec![],
        },
    );
    record
}

/// Decides `record` for the check `with_check` sets up, whose calls
/// are `calls` in writer 1.
fn decide(record: &Record) -> Result<(), Between> {
    let run = main_run("s");
    let call = record.runs[&run].calls[&w(1)]
        .iter()
        .find(|c| c.tool_use_id == "check")
        .unwrap()
        .clone();
    let d = digest("d", "k");
    record.between(&Check {
        run: &run,
        writer: w(1),
        call: &call,
        orders: (Some(10), Some(20)),
        digest: Some(&d),
    })
}

/// Adds the run `id`, its calls `calls` in `writer`, its parent `parent`.
fn add(record: &mut Record, id: RunId, writer: WriterId, calls: Vec<CallInterval>, parent: Parent) {
    record.runs.insert(
        id,
        Run {
            calls: BTreeMap::from([(writer, calls)]),
            parent,
            continued: false,
        },
    );
}

/// Adds another harness session `t`'s main run, with one call in writer
/// 2, and its observations `session`.
fn other_session(record: &mut Record, session: Session) -> Between {
    add(
        record,
        main_run("t"),
        w(2),
        vec![call("x", 1, Some(2))],
        Parent::None,
    );
    record.sessions.insert("t".to_owned(), session);
    Between {
        run: main_run("t"),
        writers: vec![w(2)],
        still_running: false,
    }
}

#[test]
fn a_check_with_no_other_run_has_nothing_between_its_matches() {
    assert_eq!(decide(&with_check()), Ok(()));
}

#[test]
fn another_session_in_another_worktree_under_the_same_key_is_apart() {
    let mut record = with_check();
    other_session(
        &mut record,
        Session {
            starts: vec![
                (Some(2), Some(digest("e", "k"))),
                (Some(3), Some(digest("f", "k"))),
            ],
            ends: vec![],
        },
    );
    assert_eq!(decide(&record), Ok(()));
}

#[test]
fn another_session_with_one_start_in_the_checks_worktree_or_a_replaced_key_runs_between() {
    for starts in [
        vec![
            (Some(2), Some(digest("e", "k"))),
            (Some(3), Some(digest("d", "k"))),
        ],
        vec![(Some(2), Some(digest("e", "old")))],
        vec![(Some(2), None)],
        vec![],
    ] {
        let mut record = with_check();
        let blocked = other_session(
            &mut record,
            Session {
                starts: starts.clone(),
                ends: vec![],
            },
        );
        assert_eq!(decide(&record), Err(blocked), "{starts:?}");
    }
}

#[test]
fn a_session_in_the_worktree_is_apart_when_it_ended_before_or_started_after_the_matches() {
    for session in [
        Session {
            starts: vec![(Some(2), Some(digest("d", "k")))],
            ends: vec![Some(5)],
        },
        Session {
            starts: vec![(Some(25), Some(digest("d", "k")))],
            ends: vec![],
        },
    ] {
        let mut record = with_check();
        other_session(&mut record, session.clone());
        assert_eq!(decide(&record), Ok(()), "{session:?}");
    }
}

#[test]
fn a_session_in_the_worktree_runs_between_when_resumed_unended_or_unordered() {
    let d = || Some(digest("d", "k"));
    for session in [
        // Ended before the first match, resumed between the two.
        Session {
            starts: vec![(Some(2), d()), (Some(15), d())],
            ends: vec![Some(5)],
        },
        // No end observation.
        Session {
            starts: vec![(Some(2), d())],
            ends: vec![],
        },
        // Its end observation keeps no hook order.
        Session {
            starts: vec![(Some(2), d())],
            ends: vec![None],
        },
        // A start observation with no hook order.
        Session {
            starts: vec![(Some(25), d()), (None, d())],
            ends: vec![],
        },
        // Resumed after its end, before the first match.
        Session {
            starts: vec![(Some(2), d()), (Some(7), d())],
            ends: vec![Some(5)],
        },
    ] {
        let mut record = with_check();
        let blocked = other_session(&mut record, session.clone());
        assert_eq!(decide(&record), Err(blocked), "{session:?}");
    }
}

#[test]
fn a_check_whose_matches_keep_no_hook_order_or_digest_is_shown_nothing_by_a_or_b() {
    let mut record = with_check();
    other_session(
        &mut record,
        Session {
            starts: vec![(Some(2), Some(digest("e", "k")))],
            ends: vec![Some(5)],
        },
    );
    let run = main_run("s");
    let call = check_call();
    let decided = record.between(&Check {
        run: &run,
        writer: w(1),
        call: &call,
        orders: (None, Some(20)),
        digest: None,
    });
    assert_eq!(decided.map_err(|b| b.run), Err(main_run("t")));
}

#[test]
fn a_run_with_no_start_observation_counts_as_in_the_worktree_and_running() {
    let mut record = with_check();
    add(
        &mut record,
        main_run("u"),
        w(3),
        vec![call("x", 1, Some(2))],
        Parent::None,
    );
    assert_eq!(decide(&record).map_err(|b| b.run), Err(main_run("u")));
}

#[test]
fn a_session_with_end_observations_but_no_start_observation_counts_as_running() {
    let mut record = with_check();
    let other = other_session(
        &mut record,
        Session {
            starts: vec![],
            ends: vec![Some(5)],
        },
    );
    assert_eq!(decide(&record), Err(other));
}

#[test]
fn the_checks_run_with_calls_in_two_writers_fails_closed() {
    let mut record = with_check();
    record
        .runs
        .get_mut(&main_run("s"))
        .unwrap()
        .calls
        .insert(w(9), vec![call("y", 1, Some(2))]);
    assert_eq!(
        decide(&record),
        Err(Between {
            run: main_run("s"),
            writers: vec![w(1), w(9)]
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            still_running: false,
        })
    );
}

/// The check's run with an `Agent` call `a` at `called`..`answered`
/// beside its check, and the subagent "sub" that call started, holding
/// `calls` in writer 4.
fn with_subagent(agent: CallInterval, calls: Vec<CallInterval>) -> Record {
    let mut record = with_check();
    record
        .runs
        .get_mut(&main_run("s"))
        .unwrap()
        .calls
        .get_mut(&w(1))
        .unwrap()
        .push(agent.clone());
    add(
        &mut record,
        sub_run("s", "sub"),
        w(4),
        calls,
        Parent::Names {
            writer: w(1),
            call: agent.tool_use_id,
        },
    );
    record
}

/// Under REC-29 (c) a run reached through a parent link is ordered by
/// the call it descends from, not by its own calls: the subagent's call
/// in writer 4 lies inside its foreground `Agent` call.
#[test]
fn a_foreground_subagent_ordered_by_its_agent_call_is_apart() {
    for agent in [call("a", 3, Some(8)), call("a", 12, Some(14))] {
        let record = with_subagent(agent.clone(), vec![call("x", 1, Some(2))]);
        assert_eq!(decide(&record), Ok(()), "{agent:?}");
    }
}

#[test]
fn a_subagent_whose_agent_call_overlaps_the_check_or_that_ran_a_background_call_runs_between() {
    let blocked = Err(sub_run("s", "sub"));
    let record = with_subagent(call("a", 9, Some(12)), vec![call("x", 1, Some(2))]);
    assert_eq!(decide(&record).map_err(|b| b.run), blocked);
    let mut record = with_subagent(call("a", 3, Some(8)), vec![background("x", 1)]);
    record.completions.insert((w(4), "x".to_owned()), seq(3));
    assert_eq!(decide(&record).map_err(|b| b.run), blocked);
}

#[test]
fn a_subagent_whose_parent_link_names_no_tool_call_orders_nothing() {
    let mut record = with_subagent(call("a", 3, Some(8)), vec![call("x", 1, Some(2))]);
    record.runs.get_mut(&sub_run("s", "sub")).unwrap().parent = Parent::NamesNothing;
    assert_eq!(decide(&record).map_err(|b| b.run), Err(sub_run("s", "sub")));
    let mut record = with_subagent(call("a", 3, Some(8)), vec![call("x", 1, Some(2))]);
    record.runs.get_mut(&sub_run("s", "sub")).unwrap().parent = Parent::Names {
        writer: w(1),
        call: "nowhere".to_owned(),
    };
    assert_eq!(decide(&record).map_err(|b| b.run), Err(sub_run("s", "sub")));
}

/// A continued subagent's run holds a call run in the background
/// (REC-02, REC-29), even with a parent link naming its `Agent` call:
/// it, and every run whose lineage passes through it, orders nothing.
#[test]
fn a_continued_subagent_counts_as_holding_a_background_call() {
    let mut record = with_subagent(call("a", 3, Some(8)), vec![call("x", 1, Some(2))]);
    assert_eq!(decide(&record), Ok(()), "before it is continued");
    record.runs.get_mut(&sub_run("s", "sub")).unwrap().continued = true;
    assert_eq!(decide(&record).map_err(|b| b.run), Err(sub_run("s", "sub")));

    let mut record = siblings(vec![check_call(), call("spawn", 12, Some(13))]);
    add(
        &mut record,
        sub_run("s", "below"),
        w(5),
        vec![call("y", 1, Some(2))],
        Parent::Names {
            writer: w(3),
            call: "spawn".to_owned(),
        },
    );
    let run = sub_run("s", "chk");
    let checked = check_call();
    let check = Check {
        run: &run,
        writer: w(3),
        call: &checked,
        orders: (Some(10), Some(20)),
        digest: None,
    };
    assert_eq!(record.between(&check), Ok(()), "before either is continued");
    record.runs.get_mut(&sub_run("s", "sib")).unwrap().continued = true;
    assert_eq!(
        record.between(&check).map_err(|b| b.run),
        Err(sub_run("s", "sib"))
    );
    record.runs.get_mut(&sub_run("s", "sib")).unwrap().continued = false;
    record
        .runs
        .get_mut(&sub_run("s", "below"))
        .unwrap()
        .continued = true;
    assert_eq!(
        record.between(&check).map_err(|b| b.run),
        Err(main_run("s")),
        "a continued run below the check's run leaves it unordered, \
         even against the run both descend from"
    );
}

/// REC-29: no result in a continued run, or in a run reached through
/// one, binds as clean, even when no other run holds a call.
#[test]
fn a_check_in_a_continued_run_or_below_one_never_binds_alone() {
    let mut record = with_check();
    assert_eq!(decide(&record), Ok(()), "alone and not continued");
    record.runs.get_mut(&main_run("s")).unwrap().continued = true;
    assert_eq!(
        decide(&record).map_err(|b| (b.run, b.still_running)),
        Err((main_run("s"), false))
    );

    let mut record = Record::default();
    add(
        &mut record,
        sub_run("s", "continued"),
        w(4),
        vec![],
        Parent::NamesNothing,
    );
    record
        .runs
        .get_mut(&sub_run("s", "continued"))
        .unwrap()
        .continued = true;
    add(
        &mut record,
        sub_run("s", "chk"),
        w(5),
        vec![check_call()],
        Parent::Names {
            writer: w(4),
            call: "spawn".to_owned(),
        },
    );
    let run = sub_run("s", "chk");
    let checked = check_call();
    let decided = record.between(&Check {
        run: &run,
        writer: w(5),
        call: &checked,
        orders: (Some(10), Some(20)),
        digest: None,
    });
    assert_eq!(
        decided.map_err(|b| b.run),
        Err(sub_run("s", "continued")),
        "a run reached through a continued one"
    );
}

/// REC-29: a continued check's run is shown apart from no other run by
/// (c), so the run named is one of those, not the check's own as
/// another.
#[test]
fn a_check_in_a_continued_run_names_another_run_where_one_blocks_it() {
    let mut record = with_subagent(call("a", 3, Some(4)), vec![call("x", 1, Some(2))]);
    let run = sub_run("s", "sub");
    record.runs.get_mut(&run).unwrap().continued = true;
    let checked = call("x", 1, Some(2));
    let decided = record.between(&Check {
        run: &run,
        writer: w(4),
        call: &checked,
        orders: (Some(10), Some(20)),
        digest: None,
    });
    assert_eq!(decided.map_err(|b| b.run), Err(main_run("s")));
}

#[test]
fn a_background_subagent_ends_at_its_completion_event_and_not_before() {
    let mut agent = background("a", 3);
    agent.answered = Some(seq(4));
    let mut record = with_subagent(agent.clone(), vec![call("x", 1, Some(2))]);
    assert_eq!(
        decide(&record).map_err(|b| b.run),
        Err(main_run("s")),
        "no completion event: the run holding the call runs on"
    );
    record.completions.insert((w(1), "a".to_owned()), seq(8));
    assert_eq!(decide(&record), Ok(()));
    record.completions.insert((w(1), "a".to_owned()), seq(10));
    assert_eq!(
        decide(&record).map_err(|b| b.run),
        Err(sub_run("s", "sub")),
        "ends at the check"
    );
}

/// Run "s" starts "sib" (2..4) then "chk" (5..20), each a subagent's
/// run; the check runs in "chk", whose calls are `chk` in writer 3.
fn siblings(chk: Vec<CallInterval>) -> Record {
    let mut record = Record::default();
    add(
        &mut record,
        main_run("s"),
        w(1),
        vec![call("sib-a", 2, Some(4)), call("chk-a", 5, Some(20))],
        Parent::None,
    );
    add(
        &mut record,
        sub_run("s", "sib"),
        w(2),
        vec![call("x", 1, Some(2))],
        Parent::Names {
            writer: w(1),
            call: "sib-a".to_owned(),
        },
    );
    add(
        &mut record,
        sub_run("s", "chk"),
        w(3),
        chk,
        Parent::Names {
            writer: w(1),
            call: "chk-a".to_owned(),
        },
    );
    record
}

#[test]
fn the_checks_subagent_holding_a_background_call_orders_nothing_through_its_parent_link() {
    let mut record = siblings(vec![background("bg", 12), check_call()]);
    record.completions.insert((w(3), "bg".to_owned()), seq(13));
    let run = sub_run("s", "chk");
    let checked = check_call();

    let decided = record.between(&Check {
        run: &run,
        writer: w(3),
        call: &checked,
        orders: (Some(10), Some(20)),
        digest: None,
    });

    assert_eq!(decided.map_err(|b| b.run), Err(main_run("s")));
}

#[test]
fn a_sibling_of_the_checks_subagent_is_apart_when_its_agent_call_was_answered_first() {
    let mut record = siblings(vec![check_call()]);
    let run = sub_run("s", "chk");
    let checked = check_call();
    let check = Check {
        run: &run,
        writer: w(3),
        call: &checked,
        orders: (Some(10), Some(20)),
        digest: None,
    };
    assert_eq!(
        record.between(&check),
        Ok(()),
        "the parent's own Agent call is the check's lineage"
    );

    record
        .runs
        .get_mut(&main_run("s"))
        .unwrap()
        .calls
        .get_mut(&w(1))
        .unwrap()[0] = call("sib-a", 5, Some(21));
    assert_eq!(
        record.between(&check).map_err(|b| b.run),
        Err(main_run("s")),
        "made in the same message as the check's subagent's Agent call"
    );
}

#[test]
fn a_call_of_the_common_run_in_another_writer_runs_between() {
    let mut record = siblings(vec![check_call()]);
    record
        .runs
        .get_mut(&main_run("s"))
        .unwrap()
        .calls
        .insert(w(5), vec![call("y", 1, Some(2))]);
    let run = sub_run("s", "chk");
    let checked = check_call();

    let decided = record.between(&Check {
        run: &run,
        writer: w(3),
        call: &checked,
        orders: (Some(10), Some(20)),
        digest: None,
    });

    assert_eq!(decided.map_err(|b| b.run), Err(main_run("s")));
}

#[test]
fn a_background_call_with_no_completion_event_runs_on_in_any_run() {
    let mut record = with_check();
    record
        .runs
        .get_mut(&main_run("s"))
        .unwrap()
        .calls
        .get_mut(&w(1))
        .unwrap()
        .push(background("q", 2));
    assert_eq!(
        decide(&record),
        Err(Between {
            run: main_run("s"),
            writers: vec![w(1)],
            still_running: true,
        })
    );
}

#[test]
fn a_parent_link_loop_or_a_parent_the_record_lacks_orders_nothing() {
    let mut record = with_check();
    add(
        &mut record,
        sub_run("s", "a"),
        w(5),
        vec![call("x", 1, Some(2))],
        Parent::Names {
            writer: w(6),
            call: "b".to_owned(),
        },
    );
    add(
        &mut record,
        sub_run("s", "b"),
        w(6),
        vec![call("b", 1, Some(2))],
        Parent::Names {
            writer: w(5),
            call: "x".to_owned(),
        },
    );
    assert_eq!(decide(&record).map_err(|b| b.run), Err(sub_run("s", "a")));
    let mut record = with_check();
    add(
        &mut record,
        sub_run("s", "a"),
        w(5),
        vec![call("x", 1, Some(2))],
        Parent::Names {
            writer: w(8),
            call: "b".to_owned(),
        },
    );
    assert_eq!(decide(&record).map_err(|b| b.run), Err(sub_run("s", "a")));
}

#[test]
fn a_subagent_whose_parent_link_names_a_call_its_parent_lacks_orders_nothing() {
    let mut record = siblings(vec![check_call()]);
    record.runs.get_mut(&sub_run("s", "chk")).unwrap().parent = Parent::Names {
        writer: w(1),
        call: "missing".to_owned(),
    };
    let run = sub_run("s", "chk");
    let checked = check_call();

    let decided = record.between(&Check {
        run: &run,
        writer: w(3),
        call: &checked,
        orders: (Some(10), Some(20)),
        digest: None,
    });

    assert_eq!(decided.map_err(|b| b.run), Err(main_run("s")));
}

#[test]
fn a_run_below_that_holds_calls_in_the_writer_its_parent_link_names_is_walked_once() {
    let mut record = siblings(vec![check_call(), call("spawn", 12, Some(13))]);
    record.runs.insert(
        sub_run("s", "loop"),
        Run {
            calls: BTreeMap::from([(w(3), vec![call("y", 14, Some(15))])]),
            parent: Parent::Names {
                writer: w(3),
                call: "spawn".to_owned(),
            },
            continued: false,
        },
    );
    let run = sub_run("s", "chk");
    let checked = check_call();

    let decided = record.between(&Check {
        run: &run,
        writer: w(3),
        call: &checked,
        orders: (Some(10), Some(20)),
        digest: None,
    });

    assert_eq!(decided, Ok(()));
}

#[test]
fn an_interim_background_end_line_orders_nothing_even_once_the_call_below_it_ends() {
    let mut agent = background("a", 3);
    agent.answered = Some(seq(4));
    let mut record = with_subagent(agent, vec![background("x", 1)]);
    record.completions.insert((w(1), "a".to_owned()), seq(8));
    assert_eq!(
        decide(&record).map_err(|b| (b.run, b.still_running)),
        Err((sub_run("s", "sub"), true)),
        "the call below runs on"
    );

    record.completions.insert((w(4), "x".to_owned()), seq(3));
    assert_eq!(
        decide(&record).map_err(|b| (b.run, b.still_running)),
        Err((sub_run("s", "sub"), false)),
        "the line before the check may be interim, as no final one follows"
    );
}

#[test]
fn a_writer_two_runs_hold_calls_in_is_the_first_run_s_in_run_order() {
    let mut record = with_check();
    add(
        &mut record,
        sub_run("s", "x"),
        w(1),
        vec![call("y", 30, Some(31))],
        Parent::NamesNothing,
    );
    add(
        &mut record,
        main_run("r"),
        w(1),
        vec![call("z", 40, Some(41))],
        Parent::None,
    );

    assert_eq!(record.index().run_of(w(1)), Some(&main_run("r")));
}

#[test]
fn the_common_run_s_own_background_call_is_ordered_by_its_completion_event() {
    let mut record = siblings(vec![check_call()]);
    record
        .runs
        .get_mut(&main_run("s"))
        .unwrap()
        .calls
        .get_mut(&w(1))
        .unwrap()
        .push(background("bg", 1));
    let run = sub_run("s", "chk");
    let checked = check_call();
    let check = Check {
        run: &run,
        writer: w(3),
        call: &checked,
        orders: (Some(10), Some(20)),
        digest: None,
    };

    record.completions.insert((w(1), "bg".to_owned()), seq(3));
    assert_eq!(
        record.between(&check),
        Ok(()),
        "a call of the common run itself, not a run reached through a parent link"
    );
    record.completions.insert((w(1), "bg".to_owned()), seq(6));
    assert_eq!(
        record.between(&check).map_err(|b| b.run),
        Err(main_run("s")),
        "ended after the call the check's run descends from was made"
    );
}

#[test]
fn a_background_call_in_a_run_below_the_check_s_subagent_orders_nothing_above_it() {
    let mut record = siblings(vec![check_call(), call("spawn", 12, Some(13))]);
    record.runs.insert(
        sub_run("s", "gc"),
        Run {
            calls: BTreeMap::from([(w(7), vec![background("y", 1)])]),
            parent: Parent::Names {
                writer: w(3),
                call: "spawn".to_owned(),
            },
            continued: false,
        },
    );
    record.completions.insert((w(7), "y".to_owned()), seq(2));
    let run = sub_run("s", "chk");
    let checked = check_call();

    let decided = record.between(&Check {
        run: &run,
        writer: w(3),
        call: &checked,
        orders: (Some(10), Some(20)),
        digest: None,
    });

    assert_eq!(decided.map_err(|b| b.run), Err(main_run("s")));
}

#[test]
fn a_completion_event_at_or_before_its_background_call_leaves_it_running() {
    let mut record = with_check();
    record
        .runs
        .get_mut(&main_run("s"))
        .unwrap()
        .calls
        .get_mut(&w(1))
        .unwrap()
        .push(background("bg", 5));
    for at in [4, 5] {
        record.completions.insert((w(1), "bg".to_owned()), seq(at));
        assert_eq!(
            decide(&record).map_err(|b| (b.run, b.still_running)),
            Err((main_run("s"), true)),
            "{at}"
        );
    }
}

#[test]
fn a_parent_link_naming_a_tool_use_id_two_calls_share_orders_nothing() {
    let mut record = siblings(vec![check_call()]);
    record
        .runs
        .get_mut(&main_run("s"))
        .unwrap()
        .calls
        .get_mut(&w(1))
        .unwrap()
        .push(call("chk-a", 21, Some(22)));
    let run = sub_run("s", "chk");
    let checked = check_call();

    let decided = record.between(&Check {
        run: &run,
        writer: w(3),
        call: &checked,
        orders: (Some(10), Some(20)),
        digest: None,
    });

    assert_eq!(decided.map_err(|b| b.run), Err(main_run("s")));
}

#[test]
fn the_walk_up_to_a_continued_run_stops_at_a_parent_link_loop() {
    let mut record = Record::default();
    for (agent, writer, parent) in [("a", 1, 2), ("b", 2, 1)] {
        add(
            &mut record,
            sub_run("s", agent),
            w(writer),
            vec![call(agent, 1, Some(2))],
            Parent::Names {
                writer: w(parent),
                call: "loop".to_owned(),
            },
        );
    }
    assert_eq!(record.index().continued_above(&sub_run("s", "a")), None);

    record.runs.get_mut(&sub_run("s", "b")).unwrap().continued = true;
    assert_eq!(
        record.index().continued_above(&sub_run("s", "a")),
        Some(sub_run("s", "b"))
    );
}

#[test]
fn the_walk_up_to_a_continued_run_ends_at_a_writer_the_node_does_not_hold() {
    let mut record = Record::default();
    add(
        &mut record,
        sub_run("s", "chk"),
        w(1),
        vec![check_call()],
        Parent::Names {
            writer: w(9),
            call: "absent".to_owned(),
        },
    );
    add(
        &mut record,
        sub_run("s", "elsewhere"),
        w(8),
        vec![call("x", 1, Some(2))],
        Parent::NamesNothing,
    );
    record
        .runs
        .get_mut(&sub_run("s", "elsewhere"))
        .unwrap()
        .continued = true;

    assert_eq!(
        record.index().continued_above(&sub_run("s", "chk")),
        None,
        "the walk stops at writer 9, never searching on to a continued run elsewhere"
    );
}

/// A run the record does not hold has no continued run above it: the
/// walk up its parent links finds nothing to start from.
#[test]
fn a_run_the_record_does_not_hold_has_no_continued_run_above_it() {
    let mut record = with_check();
    record.runs.get_mut(&main_run("s")).unwrap().continued = true;
    let index = record.index();
    assert_eq!(index.continued_above(&main_run("nowhere")), None);
    assert_eq!(
        index.continued_above(&main_run("s")),
        Some(main_run("s")),
        "the held run itself is found"
    );
}
