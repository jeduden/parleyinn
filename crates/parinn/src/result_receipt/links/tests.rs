use std::collections::BTreeSet;

use record::digest::Digest;
use record::id::Address;
use serde_json::json;

use super::*;

fn w(n: u8) -> WriterId {
    WriterId::parse(&Digest::of(&[&[n]]).to_hex()).unwrap()
}

fn seq(n: u64) -> Seq {
    Seq::new(n).unwrap()
}

fn call(id: &str, called: u64) -> CallInterval {
    CallInterval {
        tool_use_id: id.to_owned(),
        called: seq(called),
        answered: Some(seq(called + 1)),
        background: false,
    }
}

fn run(session: &str, agent: Option<&str>) -> RunId {
    (session.to_owned(), agent.map(str::to_owned))
}

fn observed(events: &[(EventKind, serde_json::Value)]) -> Observed {
    let mut observed = Observed::default();
    for (kind, content) in events {
        observed.add(*kind, content);
    }
    observed
}

#[test]
fn start_and_end_observations_keep_their_hook_order_and_worktree_digest() {
    let got = observed(&[
        (
            EventKind::HookObservation,
            json!({"hook": "SessionStart", "harness_session": "s", "hook_order": 3,
                "worktree_digest": "d", "digest_key": "k"}),
        ),
        (
            EventKind::HookObservation,
            json!({"hook": "SessionStart", "harness_session": "s", "worktree_digest": "d"}),
        ),
        (
            EventKind::HookObservation,
            json!({"hook": "SessionEnd", "harness_session": "s", "hook_order": 9}),
        ),
        (
            EventKind::HookObservation,
            json!({"hook": "SessionEnd", "harness_session": "s", "hook_order": "9"}),
        ),
        (
            EventKind::HookObservation,
            json!({"hook": "PreToolUse", "harness_session": "s", "hook_order": 4}),
        ),
        (
            EventKind::HookObservation,
            json!({"hook": "SessionStart", "harness_session": "", "hook_order": 1}),
        ),
        (
            EventKind::PromptMatch,
            json!({"hook": "SessionStart", "harness_session": "p", "hook_order": 1}),
        ),
    ]);

    let digest = WorktreeDigest {
        digest: "d".to_owned(),
        key: "k".to_owned(),
    };
    assert_eq!(
        got.sessions,
        BTreeMap::from([(
            "s".to_owned(),
            Session {
                starts: vec![(Some(3), Some(digest)), (None, None)],
                ends: vec![Some(9), None],
            }
        )])
    );
    assert!(got.completions.is_empty());
}

#[test]
fn a_completion_event_ends_the_call_in_its_background_end_line_s_writer_at_its_latest_line() {
    let line = |n| Address::new(w(1), seq(n)).to_string();
    let got = observed(&[
        (
            EventKind::CompletionEvent,
            json!({"event": line(7), "tool_use_id": "b"}),
        ),
        (
            EventKind::CompletionEvent,
            json!({"event": line(4), "tool_use_id": "b"}),
        ),
        (
            EventKind::CompletionEvent,
            json!({"event": line(5), "tool_use_id": "c"}),
        ),
        (
            EventKind::CompletionEvent,
            json!({"event": line(6), "tool_use_id": ""}),
        ),
        (
            EventKind::CompletionEvent,
            json!({"event": "no address", "tool_use_id": "d"}),
        ),
        (EventKind::CompletionEvent, json!({"tool_use_id": "e"})),
        (
            EventKind::HookObservation,
            json!({"event": line(8), "tool_use_id": "f"}),
        ),
    ]);

    assert_eq!(
        got.completions,
        BTreeMap::from([
            ((w(1), "b".to_owned()), seq(7)),
            ((w(1), "c".to_owned()), seq(5)),
        ])
    );
}

#[test]
fn each_writer_s_calls_go_to_the_run_its_lines_name_or_to_a_run_of_its_own() {
    let lines = Lines {
        named: BTreeMap::from([(w(1), run("s", None)), (w(2), run("s", None))]),
        claims: BTreeMap::new(),
        continued: BTreeSet::new(),
        unread: Vec::new(),
    };
    let calls = BTreeMap::from([
        (w(1), vec![call("a", 1)]),
        (w(2), vec![call("b", 1)]),
        (w(3), vec![call("c", 1)]),
    ]);

    let got = record(&calls, &lines, Observed::default());

    assert_eq!(got.runs.len(), 2);
    let main = &got.runs[&run("s", None)];
    assert_eq!(main.parent, Parent::None);
    assert_eq!(
        main.calls,
        BTreeMap::from([(w(1), vec![call("a", 1)]), (w(2), vec![call("b", 1)])])
    );
    let (id, own) = got.runs.iter().find(|(id, _)| id.0.is_empty()).unwrap();
    assert_eq!(id.1.as_deref(), Some(w(3).to_string().as_str()));
    assert_eq!(own.parent, Parent::NamesNothing);
    assert_eq!(own.calls, BTreeMap::from([(w(3), vec![call("c", 1)])]));
}

#[test]
fn a_subagent_run_s_parent_link_names_the_one_agent_call_of_its_session_that_claims_it() {
    let claims = |pairs: &[(u8, &str, &str)]| {
        let mut claims: BTreeMap<WriterId, Vec<(String, String)>> = BTreeMap::new();
        for (writer, agent, call) in pairs {
            claims
                .entry(w(*writer))
                .or_default()
                .push(((*agent).to_owned(), (*call).to_owned()));
        }
        claims
    };
    let named = BTreeMap::from([
        (w(1), run("s", None)),
        (w(2), run("s", Some("a"))),
        (w(3), run("s", Some("b"))),
        (w(4), run("t", None)),
    ]);
    let calls: BTreeMap<_, _> = named.keys().map(|w| (*w, vec![call("x", 1)])).collect();
    let parent_of = |claims| {
        let lines = Lines {
            named: named.clone(),
            claims,
            continued: BTreeSet::new(),
            unread: Vec::new(),
        };
        record(&calls, &lines, Observed::default()).runs[&run("s", Some("a"))]
            .parent
            .clone()
    };

    let names = Parent::Names {
        writer: w(1),
        call: "t1".to_owned(),
    };
    assert_eq!(parent_of(claims(&[(1, "a", "t1"), (4, "a", "t9")])), names);
    assert_eq!(parent_of(claims(&[(1, "b", "t1")])), Parent::NamesNothing);
    assert_eq!(
        parent_of(claims(&[(1, "a", "t1"), (1, "a", "t2")])),
        Parent::NamesNothing
    );
    assert_eq!(
        parent_of(claims(&[(1, "a", "t1"), (3, "a", "t3")])),
        Parent::NamesNothing
    );
    assert_eq!(parent_of(claims(&[(5, "a", "t1")])), Parent::NamesNothing);
}

#[test]
fn a_subagent_run_s_writer_is_found_only_when_one_writer_names_it() {
    let lines = Lines {
        named: BTreeMap::from([
            (w(1), run("s", None)),
            (w(2), run("s", Some("a"))),
            (w(3), run("s", Some("b"))),
            (w(4), run("s", Some("b"))),
        ]),
        claims: BTreeMap::new(),
        continued: BTreeSet::new(),
        unread: Vec::new(),
    };

    assert_eq!(lines.agents().writer_of("s", "a"), Some(w(2)));
    assert_eq!(lines.agents().writer_of("s", "b"), None);
    assert_eq!(lines.agents().writer_of("t", "a"), None);
}

#[test]
fn an_observation_or_completion_event_that_does_not_read_is_counted_as_unread() {
    let got = observed(&[
        (EventKind::HookObservation, json!({"hook": "SessionStart"})),
        (
            EventKind::HookObservation,
            json!({"hook": "SessionEnd", "harness_session": ""}),
        ),
        (EventKind::HookObservation, json!({"hook": "PreToolUse"})),
        (
            EventKind::CompletionEvent,
            json!({"event": "no address", "tool_use_id": "b"}),
        ),
        (
            EventKind::CompletionEvent,
            json!({
                "event": format!("parinn:room/{}/w/{}/3", "ab".repeat(32), w(1)),
                "tool_use_id": "b",
            }),
        ),
        (
            EventKind::HookObservation,
            json!({"hook": "SessionEnd", "harness_session": "s", "hook_order": "7"}),
        ),
        (
            EventKind::HookObservation,
            json!({"hook": "SessionEnd", "harness_session": "s", "hook_order": null}),
        ),
        (
            EventKind::HookObservation,
            json!({"hook": "SessionStart", "harness_session": "s", "worktree_digest": "d"}),
        ),
    ]);

    assert_eq!(
        got.unread,
        [
            "a start or end observation names no harness session",
            "a start or end observation names no harness session",
            "a completion event names no background-end line or tool call",
            "a completion event names no background-end line or tool call",
            "a start or end observation's hook order does not read",
            "a start observation's worktree digest does not read",
        ]
    );
    assert!(
        got.completions.is_empty(),
        "a room-scoped line ends nothing"
    );
    assert_eq!(got.sessions["s"].ends, [None, None]);
}

#[test]
fn a_subagent_run_two_writers_name_has_a_parent_link_naming_no_tool_call() {
    let lines = Lines {
        named: BTreeMap::from([
            (w(1), run("s", None)),
            (w(2), run("s", Some("a"))),
            (w(3), run("s", Some("a"))),
        ]),
        claims: BTreeMap::from([(w(1), vec![("a".to_owned(), "t1".to_owned())])]),
        continued: BTreeSet::new(),
        unread: Vec::new(),
    };
    let calls: BTreeMap<_, _> = lines
        .named
        .keys()
        .map(|w| (*w, vec![call("x", 1)]))
        .collect();

    let got = record(&calls, &lines, Observed::default());

    assert_eq!(got.runs[&run("s", Some("a"))].parent, Parent::NamesNothing);
}

#[test]
fn a_subagent_run_a_tool_result_continues_orders_nothing_and_holds_a_background_call() {
    let lines = Lines {
        named: BTreeMap::from([
            (w(1), run("s", None)),
            (w(2), run("s", Some("a"))),
            (w(3), run("s", Some("b"))),
        ]),
        claims: BTreeMap::from([(
            w(1),
            vec![
                ("a".to_owned(), "t1".to_owned()),
                ("b".to_owned(), "t2".to_owned()),
            ],
        )]),
        continued: BTreeSet::from(["a".to_owned(), "c".to_owned()]),
        unread: Vec::new(),
    };
    let calls: BTreeMap<_, _> = lines
        .named
        .keys()
        .map(|w| (*w, vec![call("x", 1)]))
        .collect();

    let got = record(&calls, &lines, Observed::default());

    let continued = &got.runs[&run("s", Some("a"))];
    assert_eq!(continued.parent, Parent::NamesNothing, "a second claim");
    assert!(continued.continued);
    let named = &got.runs[&run("s", Some("b"))];
    assert_eq!(
        named.parent,
        Parent::Names {
            writer: w(1),
            call: "t2".to_owned(),
        }
    );
    assert!(!named.continued);
    assert!(
        !got.runs[&run("s", None)].continued,
        "a main run has no agent id"
    );
}
