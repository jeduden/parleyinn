use serde_json::{Value, json};

use super::*;

fn of(line: &Value) -> Marks {
    Marks::of(
        EventKind::TranscriptLine,
        Some(&json!({"line": 7, "text": line.to_string()})),
    )
}

fn typed(text: &str) -> Value {
    json!({"type": "user", "sessionId": "s", "promptSource": "sdk",
        "timestamp": "2026-01-01T00:00:00.000Z",
        "message": {"role": "user", "content": text}})
}

fn result(result: &Value) -> Value {
    json!({"type": "user", "sessionId": "s", "toolUseResult": result,
        "message": {"content": [{"type": "tool_result", "tool_use_id": "c1"}]}})
}

#[test]
fn a_typed_line_names_its_run_and_starts_a_turn() {
    let marks = of(&typed("hi"));

    assert_eq!((marks.line, marks.turn), (Some(7), Some(Turn::Typed)));
    assert_eq!(marks.run.unwrap().name(), "s");
    assert_eq!(marks.at, instant("2026-01-01T00:00:00Z"));
}

#[test]
fn a_meta_line_command_output_and_a_tool_result_start_no_turn() {
    let mut meta = typed("hi");
    meta["isMeta"] = json!(true);
    let output = typed("<local-command-stdout>ok</local-command-stdout>");

    for line in [meta, output, result(&json!({}))] {
        assert_eq!(of(&line).turn, None, "{line}");
    }
    let blocks = json!({"type": "user", "promptSource": "typed",
        "message": {"content": [{"type": "text", "text": "hi"}]}});
    assert_eq!(of(&blocks).turn, Some(Turn::Typed));
}

#[test]
fn a_coordinator_message_is_a_tool_supplied_turn() {
    let line = json!({"type": "user", "isMeta": true, "agentId": "a", "sessionId": "s",
        "origin": {"kind": "coordinator"}, "message": {"content": "also echo two"}});

    let marks = of(&line);

    assert_eq!(marks.turn, Some(Turn::Tool));
    assert_eq!(marks.run.unwrap().name(), "s/a");
}

/// The first line of a subagent's transcript: its delegated task.
fn delegated() -> Value {
    json!({"type": "user", "sessionId": "s", "agentId": "a", "isSidechain": true,
        "parentUuid": null, "message": {"role": "user", "content": "look around"}})
}

#[test]
fn a_subagent_s_delegated_task_starts_a_turn_that_is_never_the_user_s() {
    let marks = of(&delegated());

    assert_eq!(marks.turn, Some(Turn::Delegated));
    for provenance in [Provenance::User, Provenance::HarnessText] {
        let marks = marks.clone().under(&provenance);
        assert_eq!(marks.turn, Some(Turn::Delegated), "{provenance:?}");
    }
}

#[test]
fn only_an_unflagged_line_of_a_subagent_with_no_parent_is_its_delegated_task() {
    let with = |key: &str, value: Value| {
        let mut line = delegated();
        line[key] = value;
        line
    };
    let mut unstated = delegated();
    unstated.as_object_mut().unwrap().remove("parentUuid");
    let answer = json!({"content": [{"type": "tool_result", "tool_use_id": "c"}]});

    for (line, turn) in [
        (unstated, None),
        (with("parentUuid", json!("u")), None),
        (with("agentId", json!("")), None),
        (with("isMeta", json!(true)), None),
        (with("message", answer), None),
        (with("isMeta", json!(false)), Some(Turn::Delegated)),
        (
            with("origin", json!({"kind": "coordinator"})),
            Some(Turn::Tool),
        ),
    ] {
        assert_eq!(of(&line).turn, turn, "{line}");
    }
}

#[test]
fn the_first_line_alone_of_each_recorded_subagent_transcript_is_its_delegated_task() {
    let recorded = testkit::repo_root().join("testdata/claude-code");
    let transcripts: Vec<_> = crate::transcripts(&recorded)
        .unwrap()
        .into_iter()
        .filter(|path| path.parent().is_some_and(|dir| dir.ends_with("subagents")))
        .collect();
    assert!(!transcripts.is_empty());

    for path in transcripts {
        let text = std::fs::read_to_string(&path).unwrap();
        let tasks: Vec<usize> = text
            .lines()
            .zip(1..)
            .filter(|(line, _)| {
                of(&serde_json::from_str(line).unwrap()).turn == Some(Turn::Delegated)
            })
            .map(|(_, number)| number)
            .collect();
        assert_eq!(tasks, [1], "{}", path.display());
    }
}

#[test]
fn a_user_or_assistant_line_says_whether_it_is_a_turn_end_and_no_other_line_does() {
    let reply = |stopped: Value| json!({"type": "assistant", "message": {"stop_reason": stopped}});

    for (line, want) in [
        (reply(json!("end_turn")), Some(true)),
        (reply(json!("tool_use")), Some(false)),
        (reply(Value::Null), Some(false)),
        (typed("hi"), Some(false)),
        (result(&json!({})), Some(false)),
        (json!({"type": "system", "subtype": "turn_duration"}), None),
        (json!({"type": "attachment"}), None),
    ] {
        assert_eq!(of(&line).turn_end, want, "{line}");
    }
}

#[test]
fn a_compact_boundary_line_is_a_compaction() {
    assert!(of(&json!({"type": "system", "subtype": "compact_boundary"})).compaction);
    assert!(!of(&json!({"type": "system", "subtype": "turn_duration"})).compaction);
}

#[test]
fn an_assistant_line_names_its_subagent_and_message_calls() {
    let line = json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "id": "a", "name": "Agent"},
        {"type": "tool_use", "id": "b", "name": "SendMessage"},
        {"type": "tool_use", "id": "c", "name": "Bash"},
        {"type": "tool_use", "name": "Agent"},
        {"type": "tool_use", "id": "d", "name": "Task"},
    ]}});

    let marks = of(&line);

    assert_eq!(marks.subagent_calls, ["a"]);
    assert_eq!(marks.message_calls, ["b"]);
}

#[test]
fn a_tool_result_says_whether_it_reports_starts_or_runs_on() {
    let started = |continued| {
        Some(Answer::Started {
            call: "c1".to_owned(),
            agent: "a".to_owned(),
            continued,
        })
    };

    for (said, want) in [
        (
            json!({"status": "completed", "agentId": "a"}),
            Some(Answer::Report {
                call: "c1".to_owned(),
                agent: "a".to_owned(),
            }),
        ),
        (
            json!({"status": "async_launched", "agentId": "a"}),
            started(false),
        ),
        (json!({"isAsync": true, "agentId": "a"}), started(false)),
        (json!({"resumedAgentId": "a"}), started(true)),
        (
            json!({"backgroundTaskId": "t"}),
            Some(Answer::Background {
                call: "c1".to_owned(),
            }),
        ),
        (json!({"stdout": ""}), None),
    ] {
        assert_eq!(of(&result(&said)).answer, want, "{said}");
    }
}

#[test]
fn a_background_end_line_names_the_call_it_ends() {
    let line = json!({"type": "user", "promptSource": "system",
        "origin": {"kind": "task-notification"}, "message": {"content":
        "<task-notification>\n<task-id>t</task-id>\n<tool-use-id>c1</tool-use-id>\n"}});

    let marks = of(&line);

    assert_eq!(marks.ended_call.as_deref(), Some("c1"));
    assert_eq!(marks.turn, None);
}

#[test]
fn a_start_or_end_observation_says_its_harness_session_and_hook_order() {
    let observed = |content: Value| {
        Marks::of(EventKind::HookObservation, Some(&content)).harness_session_observed
    };
    let of_s = |start, hook_order| {
        Some(Observation {
            harness_session: "s".to_owned(),
            start,
            hook_order,
        })
    };

    for (hook, start) in [("SessionStart", true), ("SessionEnd", false)] {
        for (order, read) in [
            (json!(4), Some(4)),
            (json!("4"), None),
            (json!(-4), None),
            (Value::Null, None),
        ] {
            let content = json!({"hook": hook, "harness_session": "s", "hook_order": order});
            assert_eq!(observed(content.clone()), of_s(start, read), "{content}");
        }
        let unordered = json!({"hook": hook, "harness_session": "s"});
        assert_eq!(observed(unordered), of_s(start, None));
        // Of no harness session, it says nothing.
        for unnamed in [
            json!({"hook": hook}),
            json!({"hook": hook, "harness_session": ""}),
        ] {
            assert_eq!(observed(unnamed), None);
        }
    }
    for other in [
        json!({"hook": "PreToolUse", "harness_session": "s", "hook_order": 4}),
        json!({"harness_session": "s", "hook_order": 4}),
    ] {
        assert_eq!(observed(other), None);
    }
}

#[test]
fn other_events_say_at_most_their_line() {
    assert_eq!(Marks::of(EventKind::TranscriptLine, None), Marks::default());
    let repeat = Marks::of(EventKind::RepeatReference, Some(&json!({"line": 3})));
    assert_eq!(repeat.line, Some(3));
    let unparsed = Marks::of(EventKind::UnparsedLine, Some(&json!({"line": 5})));
    assert_eq!(unparsed.line, Some(5));
    let recall = Marks::of(EventKind::Recall, Some(&json!({"line": 3})));
    assert_eq!(recall, Marks::default());
}

#[test]
fn a_line_that_is_no_object_keeps_only_its_number() {
    let marks = Marks::of(
        EventKind::TranscriptLine,
        Some(&json!({"line": 4, "text": "[1]"})),
    );

    assert_eq!(
        marks,
        Marks {
            line: Some(4),
            ..Marks::default()
        }
    );
}

#[test]
fn a_revived_agent_id_alone_continues_its_run() {
    let want = Answer::Started {
        call: "c1".to_owned(),
        agent: "a".to_owned(),
        continued: true,
    };

    assert_eq!(
        of(&result(&json!({"revivedAgentId": "a"}))).answer,
        Some(want)
    );
}

#[test]
fn an_empty_id_names_no_run_and_no_subagent() {
    let mut main = typed("hi");
    main["agentId"] = json!("");
    let mut nameless = typed("hi");
    nameless["sessionId"] = json!("");

    assert_eq!(of(&main).run.unwrap().name(), "s");
    assert_eq!(of(&nameless).run, None);
    for said in [
        json!({"agentId": ""}),
        json!({"resumedAgentId": "", "revivedAgentId": ""}),
        json!({"backgroundTaskId": ""}),
    ] {
        assert_eq!(of(&result(&said)).answer, None, "{said}");
    }
}

#[test]
fn a_line_of_another_type_names_its_run_and_nothing_else() {
    let marks = of(&json!({"type": "attachment", "sessionId": "s"}));

    assert_eq!(marks.run.unwrap().name(), "s");
    assert_eq!((marks.turn, marks.answer), (None, None));
}

#[test]
fn only_a_typed_line_the_record_calls_the_user_s_starts_a_user_turn() {
    let coordinator = json!({"type": "user", "origin": {"kind": "coordinator"}});
    for (line, provenance, want) in [
        (typed("hi"), Provenance::User, Turn::User),
        (typed("hi"), Provenance::HarnessText, Turn::Typed),
        (coordinator.clone(), Provenance::HarnessText, Turn::Tool),
        (coordinator, Provenance::User, Turn::Tool),
    ] {
        assert_eq!(of(&line).under(&provenance).turn, Some(want), "{line}");
    }
    let meta = json!({"type": "system"});
    assert_eq!(of(&meta).under(&Provenance::User).turn, None);
}

#[test]
fn a_tool_result_with_no_call_id_or_no_structured_result_says_nothing() {
    let mut nameless = result(&json!({"agentId": "a"}));
    nameless["message"]["content"][0]
        .as_object_mut()
        .unwrap()
        .remove("tool_use_id");
    let mut unstructured = result(&json!({}));
    unstructured
        .as_object_mut()
        .unwrap()
        .remove("toolUseResult");
    let mut two = result(&json!({"agentId": "a"}));
    let block = two["message"]["content"][0].clone();
    two["message"]["content"]
        .as_array_mut()
        .unwrap()
        .push(block);

    for line in [nameless, unstructured, two] {
        assert_eq!(of(&line).answer, None, "{line}");
    }
}

#[test]
fn a_stamp_is_the_instant_it_names_and_an_ill_formed_one_is_none() {
    let at = |stamp: &str| instant(stamp);

    assert_eq!(at("1970-01-01T00:00:01Z"), Some((1, 0)));
    assert_eq!(at("1970-01-01T00:00:01.5Z"), Some((1, 500_000_000)));
    assert_eq!(at("1970-01-01T00:00:01.000000007Z"), Some((1, 7)));
    assert_eq!(at("1970-01-01T01:00:00+01:00"), Some((0, 0)));
    assert!(at("2026-01-01T00:00:00.100Z") < at("2026-01-01T00:00:00.2Z"));
    for ill in ["", "2026-01-01", "yesterday", "2026-13-01T00:00:00Z"] {
        assert_eq!(at(ill), None, "{ill}");
    }
}
