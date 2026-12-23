use std::collections::BTreeSet;

use record::digest::Digest;
use record::id::{Seq, WriterId};
use serde_json::{Value, json};

use super::*;
use crate::tests::{DEV, Process};

fn at(seq: u64) -> Address {
    in_writer(b"w", seq)
}

/// Event `seq` of the writer `name` names.
fn in_writer(name: &[u8], seq: u64) -> Address {
    let writer = WriterId::parse(&Digest::of(&[name]).to_hex()).unwrap();
    Address::new(writer, Seq::new(seq).unwrap())
}

fn moment(seq: u64) -> Seq {
    Seq::new(seq).unwrap()
}

/// The interval of call `id`, event `call`, answered by event `result`.
fn interval(id: &str, call: u64, result: Option<u64>) -> CallInterval {
    CallInterval {
        tool_use_id: id.to_owned(),
        called: moment(call),
        answered: result.map(moment),
        background: false,
    }
}

/// The candidate `id` whose call is event `call`, answered by the next
/// event, passing or not.
fn candidate(id: &str, call: u64, passed: bool) -> CheckEvents {
    CheckEvents {
        call: at(call),
        passed,
        ran: interval(id, call, Some(call + 1)),
    }
}

fn call_text(id: &str, tool: &str, command: &str) -> String {
    json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "id": id, "name": tool, "input": {"command": command}}
    ]}})
    .to_string()
}

fn result_text(id: &str, is_error: Option<Value>) -> String {
    let mut block = json!({"type": "tool_result", "tool_use_id": id, "content": "is_error true"});
    if let Some(e) = is_error {
        block["is_error"] = e;
    }
    json!({"type": "user", "message": {"content": [block]}}).to_string()
}

/// A line a test holds, which [`find`] borrows as a [`Line`].
struct Held {
    address: Address,
    class: Class,
    text: String,
}

impl Held {
    fn line(&self) -> Line<'_> {
        Line {
            address: self.address,
            class: self.class,
            text: &self.text,
        }
    }
}

/// What capture recorded of the tool calls among `lines`, all of one
/// writer's log and in its order, as [`Scan`] reads them.
fn find<'a>(lines: impl IntoIterator<Item = Line<'a>>, commands: &[String]) -> WriterCalls {
    let bookkeeping = Bookkeeping::supported();
    let mut scan = Scan::new(commands, &bookkeeping);
    for line in lines {
        scan.add(line);
    }

    scan.finish()
}

/// The tool calls of `writer`'s log as [`writer_calls`] reads them,
/// bookkeeping lines told by the supported versions' shapes.
fn calls_in(
    store: &Store,
    writer: WriterId,
    commands: &[String],
) -> Result<WriterCalls, StoreError> {
    writer_calls(store, writer, commands, &Bookkeeping::supported())
}

/// The candidates [`find`] finds among `lines`.
fn found(lines: &[Held], commands: &[String]) -> Vec<Vec<CheckEvents>> {
    find(lines.iter().map(Held::line), commands).candidates
}

/// The planned commands `commands` name, indexed as [`Scan`] does.
fn index<'a>(commands: &[&'a str]) -> BTreeMap<&'a str, usize> {
    commands.iter().enumerate().map(|(i, c)| (*c, i)).collect()
}

/// The tool calls the assistant line `text` makes.
fn calls(text: &str, index: &BTreeMap<&str, usize>) -> Vec<Called> {
    calls_of(&parsed(text), index)
}

/// The tool results the user line `text` holds.
fn results(text: &str) -> Vec<(String, bool)> {
    results_of(&parsed(text))
}

fn called(id: &str, planned: Option<usize>, background: bool) -> Called {
    Called {
        id: id.to_owned(),
        planned,
        background,
    }
}

fn call(seq: u64, id: &str, command: &str) -> Held {
    Held {
        address: at(seq),
        class: Class::Call,
        text: call_text(id, BASH, command),
    }
}

fn result(seq: u64, id: &str, is_error: Option<Value>) -> Held {
    Held {
        address: at(seq),
        class: Class::Result,
        text: result_text(id, is_error),
    }
}

#[test]
fn a_call_is_read_from_its_structural_fields_alone() {
    let index = index(&["x.sh a"]);
    assert_eq!(
        calls(&call_text("t1", BASH, "x.sh a"), &index),
        [called("t1", Some(0), false)]
    );
    for (text, call) in [
        (call_text("t1", "Read", "x.sh a"), called("t1", None, false)),
        (call_text("t1", BASH, "x.sh b"), called("t1", None, false)),
        (
            json!({"type": "assistant", "message": {"content": [
                {"type": "tool_use", "id": "t1", "name": BASH, "input": {"cmd": "x.sh a"}}
            ]}})
            .to_string(),
            called("t1", None, false),
        ),
        (
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use",
                "id": "t1", "name": "Agent", "input": {"run_in_background": true}}]}})
            .to_string(),
            called("t1", None, true),
        ),
        (
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use",
                "id": "t1", "name": BASH, "input": {"command": "x.sh a",
                "run_in_background": "true"}}]}})
            .to_string(),
            called("t1", Some(0), true),
        ),
        (
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use",
                "id": "t1", "name": BASH, "input": {"command": "x.sh a",
                "run_in_background": null}}]}})
            .to_string(),
            called("t1", Some(0), true),
        ),
        (
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use",
                "id": "t1", "name": BASH, "input": {"command": "x.sh a",
                "run_in_background": false}}]}})
            .to_string(),
            called("t1", Some(0), false),
        ),
        (call_text("", BASH, "x.sh a"), Called::unknown()),
        (
            json!({"type": "assistant", "message": {"content": [
                {"type": "tool_use", "name": BASH, "input": {"command": "x.sh a"}}
            ]}})
            .to_string(),
            Called::unknown(),
        ),
        (
            json!({"type": "assistant", "message": {"content": [
                {"type": "tool_use", "id": "t1", "name": "Edit"}
            ]}})
            .to_string(),
            called("t1", None, false),
        ),
    ] {
        assert_eq!(calls(&text, &index), [call], "{text}");
    }
    for text in [
        json!({"type": "assistant", "message": {"content": [
            {"type": "text", "id": "t1", "name": BASH, "input": {"command": "x"}}
        ]}})
        .to_string(),
        result_text("t1", None),
        "not json".to_owned(),
        json!({"type": "assistant", "message": {"content": "x"}}).to_string(),
        json!([1]).to_string(),
    ] {
        assert!(calls(&text, &index).is_empty(), "{text}");
    }
}

#[test]
fn a_result_passes_only_when_is_error_is_absent_or_false() {
    for (is_error, passed) in [
        (None, true),
        (Some(json!(false)), true),
        (Some(json!(true)), false),
        (Some(json!("false")), false),
        (Some(json!(null)), false),
    ] {
        assert_eq!(
            results(&result_text("t1", is_error.clone())),
            [("t1".to_owned(), passed)],
            "{is_error:?}"
        );
    }
    for id in [None, Some(json!("")), Some(json!(7)), Some(json!(null))] {
        let mut block = json!({"type": "tool_result", "is_error": false});
        if let Some(id) = id.clone() {
            block["tool_use_id"] = id;
        }
        let line = json!({"type": "user", "message": {"content": [block]}});
        assert_eq!(
            results(&line.to_string()),
            [],
            "a result with tool-use id {id:?} answers nothing"
        );
    }
    assert!(results(&call_text("t1", BASH, "x")).is_empty());
}

#[test]
fn each_call_of_a_command_with_the_result_that_answers_it_is_a_candidate() {
    let lines = [
        call(1, "a", "check fmt"),
        result(2, "a", Some(json!(true))),
        call(3, "b", "check fmt"),
        result(4, "b", None),
        call(5, "c", "check lint"),
        result(6, "c", Some(json!(true))),
    ];
    let commands = ["check fmt", "check lint", "check test"].map(str::to_owned);

    let got = found(&lines, &commands);

    assert_eq!(
        got,
        [
            vec![candidate("a", 1, false), candidate("b", 3, true)],
            vec![candidate("c", 5, false)],
            vec![],
        ]
    );
}

#[test]
fn a_command_must_match_byte_for_byte() {
    let lines = [call(1, "a", "check fmt "), result(2, "a", None)];

    assert_eq!(found(&lines, &["check fmt".to_owned()]), [vec![]]);
}

#[test]
fn a_call_without_exactly_one_result_is_no_candidate() {
    let unanswered = [
        call(1, "a", "check fmt"),
        result(2, "a", None),
        call(3, "b", "check fmt"),
    ];
    let answered_twice = [
        call(1, "a", "check fmt"),
        result(2, "a", None),
        result(3, "a", None),
    ];

    assert_eq!(
        found(&unanswered, &["check fmt".to_owned()]),
        [vec![candidate("a", 1, true)]]
    );
    assert_eq!(found(&answered_twice, &["check fmt".to_owned()]), [vec![]]);
}

#[test]
fn a_result_in_another_writer_s_log_never_answers_a_call() {
    let mut elsewhere = result(2, "a", None);
    elsewhere.address = in_writer(b"other", 2);
    let lines = [call(1, "a", "check fmt"), elsewhere];

    assert_eq!(found(&lines, &["check fmt".to_owned()]), [vec![]]);
}

#[test]
fn only_a_tool_call_or_a_line_that_may_hold_a_tool_result_has_a_class() {
    assert_eq!(class(&Provenance::ToolCall), Some(Class::Call));
    for result in [
        Provenance::ToolResult(BASH.to_owned()),
        Provenance::ToolResult("Edit".to_owned()),
        Provenance::Mcp("m".to_owned()),
        Provenance::Web,
        Provenance::File,
        Provenance::SubagentResult,
    ] {
        assert_eq!(class(&result), Some(Class::Result), "{result:?}");
    }
    assert_eq!(
        class(&Provenance::HarnessText),
        Some(Class::Unclassified),
        "a line kept whole as format drift may hold a tool call"
    );
    assert_eq!(
        class(&Provenance::Unparsed),
        Some(Class::Unclassified),
        "so may a line of a type no supported version records"
    );
    assert!(recorded_line(EventKind::TranscriptLine) && recorded_line(EventKind::UnparsedLine));
    assert!(!recorded_line(EventKind::HookObservation));
    for other in [
        Provenance::User,
        Provenance::Assistant,
        Provenance::Structural,
        Provenance::HarnessMeta,
    ] {
        assert_eq!(class(&other), None, "{other:?}");
    }
}

#[test]
fn every_tool_call_is_kept_with_when_it_ran_answered_or_not() {
    let mut edit = call(3, "e", "x");
    edit.text = call_text("e", "Edit", "x");
    let mut background = call(7, "b", "sleep 9");
    background.text = json!({"type": "assistant", "message": {"content": [{"type": "tool_use",
        "id": "b", "name": BASH, "input": {"command": "sleep 9", "run_in_background": true}}]}})
    .to_string();
    let lines = [
        call(1, "a", "check fmt"),
        result(2, "a", None),
        edit,
        call(4, "u", "sleep 9"),
        result(5, "e", None),
        result(6, "e", None),
        background,
        result(8, "b", None),
        Held {
            address: at(9),
            class: Class::Call,
            text: "not json".to_owned(),
        },
        result(10, "", None),
    ];

    let got = find(lines.iter().map(Held::line), &["check fmt".to_owned()]);

    assert_eq!(got.candidates, [vec![candidate("a", 1, true)]]);
    assert_eq!(
        got.calls,
        [
            interval("a", 1, Some(2)),
            interval("e", 3, Some(6)),
            interval("u", 4, None),
            CallInterval {
                background: true,
                ..interval("b", 7, Some(8))
            },
            CallInterval {
                tool_use_id: String::new(),
                background: true,
                ..interval("", 9, None)
            },
        ]
    );
}

#[test]
fn each_tool_call_a_harness_text_line_seems_to_make_names_none_and_runs_on() {
    let two = json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "id": "h", "name": BASH, "input": {"command": "check fmt"}},
        {"type": "tool_use", "id": "i", "name": "Edit", "input": {}}
    ]}})
    .to_string();
    let harness = |seq, text: String| Held {
        address: at(seq),
        class: Class::Unclassified,
        text,
    };
    let lines = [
        call(1, "a", "check fmt"),
        harness(2, result_text("a", None)),
        harness(3, two),
        harness(4, "a system reminder".to_owned()),
        harness(
            4,
            json!({"type": "x-new", "message": {"content": [{"type": "tool_use"}]}}).to_string(),
        ),
        harness(
            4,
            json!({"type": "x-new", "message": {"content": "text"}}).to_string(),
        ),
        harness(5, String::new()),
        result(6, "h", None),
    ];

    let got = find(lines.iter().map(Held::line), &["check fmt".to_owned()]);

    assert_eq!(
        got.candidates,
        [vec![]],
        "it answers nothing, and is no check"
    );
    let unknown = CallInterval {
        tool_use_id: String::new(),
        background: true,
        ..interval("", 3, None)
    };
    assert_eq!(
        got.calls,
        [
            interval("a", 1, None),
            unknown.clone(),
            unknown.clone(),
            CallInterval {
                called: moment(4),
                ..unknown.clone()
            },
            CallInterval {
                called: moment(4),
                ..unknown.clone()
            },
            CallInterval {
                called: moment(5),
                ..unknown
            }
        ],
        "its tool-use ids are never read, and a text that is no JSON seems one call"
    );
}

#[test]
fn a_bookkeeping_line_makes_no_call_whatever_copy_of_one_it_holds() {
    let copy = json!({"type": "api-request-blob", "sessionId": "s", "hash": "h",
    "message": {"role": "assistant", "content": [
        {"type": "tool_use", "id": "a", "name": BASH, "input": {"command": "check fmt"}},
        {"type": "tool_use", "id": "b", "name": "Edit", "input": {}}
    ]}});
    let mut drifted = copy.clone();
    drifted.as_object_mut().unwrap().remove("hash");
    let harness = |seq, text: &Value| Held {
        address: at(seq),
        class: Class::Unclassified,
        text: text.to_string(),
    };
    let lines = [
        call(1, "a", "check fmt"),
        result(2, "a", None),
        harness(3, &copy),
        harness(4, &drifted),
    ];

    let got = find(lines.iter().map(Held::line), &["check fmt".to_owned()]);

    assert_eq!(got.candidates, [vec![candidate("a", 1, true)]]);
    let unknown = CallInterval {
        tool_use_id: String::new(),
        background: true,
        ..interval("", 4, None)
    };
    assert_eq!(
        got.calls,
        [interval("a", 1, Some(2)), unknown.clone(), unknown],
        "the copy that fits its shape makes none; the one that drifts is never \
         classified by its fields, so each tool call it seems to make runs on"
    );
}

/// A process that ingested a transcript of `lines` as run `t`.
fn ingested(lines: &[Value]) -> Process {
    let p = Process::new();
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let path = p.transcript(&format!("not json\n{text}"));
    let (code, _, err) = p.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    p
}

#[test]
fn a_tool_call_line_whose_text_is_gone_is_read_as_a_call_that_names_none() {
    let p = ingested(&testkit::transcript::pair(1, "ok").unwrap());
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let run = store.ingested_runs().unwrap()[0].writer;
    let log = store.log(run).unwrap();
    let called = log
        .iter()
        .find(|e| line(e).is_some_and(|l| l.class == Class::Call))
        .unwrap();
    let mut gone = called.clone();
    gone.content = None;

    assert_eq!(
        line(&gone).map(|l| (l.class, l.text)),
        Some((Class::Call, "")),
        "it is still read, so it runs on"
    );
}

#[test]
fn an_event_that_records_no_transcript_line_is_never_read_as_one() {
    let p = ingested(&testkit::transcript::pair(1, "ok").unwrap());
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let run = store.ingested_runs().unwrap()[0].writer;
    let log = store.log(run).unwrap();
    let called = log
        .iter()
        .find(|e| line(e).is_some_and(|l| l.class == Class::Call))
        .unwrap();
    let mut other = called.clone();
    other.link.header.kind = EventKind::HookObservation;

    assert!(line(&other).is_none(), "its class is never read");
}

#[test]
fn only_the_writers_of_this_node_s_own_ingested_runs_are_read() {
    let mut pair = testkit::transcript::pair(1, "ok").unwrap();
    pair[0]["message"]["content"][0]["input"]["command"] = json!("check fmt");
    pair[1]["message"]["content"][0]["is_error"] = json!(false);
    let mut text = testkit::transcript::recorded("an assistant's text", |l| {
        l["type"] == "assistant" && l["message"]["content"][0]["type"] == "text"
    })
    .unwrap();
    text["message"]["content"][0]["text"] = json!("check fmt");
    text["uuid"] = json!("8d0c2b8e-0000-4000-8000-000000000001");
    pair.push(text);
    let p = ingested(&pair);
    let key = p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        key::signing::DeviceKey::fetch(home.key_store().as_ref(), &key::key_store::Entry::device())
            .unwrap()
            .public()
    });
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();

    let writers = run_writers(&store, &key).unwrap().own;

    let runs: Vec<WriterId> = store
        .ingested_runs()
        .unwrap()
        .iter()
        .map(|r| r.writer)
        .collect();
    assert_eq!(writers, runs, "the device seat is no run of this node's");
    let log = store.log(writers[0]).unwrap();
    let transcript_lines = log
        .iter()
        .filter(|e| recorded_line(e.link.header.kind))
        .count();
    let classes: Vec<Class> = log.iter().filter_map(line).map(|l| l.class).collect();
    assert_eq!(
        classes,
        [Class::Unclassified, Class::Call, Class::Result],
        "the unparsed first line is read for the tool calls it seems to make"
    );
    assert!(
        transcript_lines > classes.len(),
        "a transcript line with no class is left unread"
    );
    let got = calls_in(&store, writers[0], &["check fmt".to_owned()]).unwrap();
    assert_eq!(got.candidates[0].len(), 1);
    assert!(got.candidates[0][0].passed);
    assert_eq!(got.calls.len(), 2);
    assert!(
        got.calls[0].tool_use_id.is_empty() && got.calls[0].background,
        "the unparsed first line, no JSON, seems one call that names none"
    );
    assert_eq!(
        got.calls[1].answered,
        Some(got.candidates[0][0].ran.answered.unwrap()),
    );
    assert!(
        got.calls[1].called < got.calls[1].answered.unwrap(),
        "its tool result's line comes after its call's in the log"
    );
    let peer = key::signing::DeviceKey::from_seed(&format!("ed25519:{}", "09".repeat(32))).unwrap();
    assert_eq!(
        run_writers(&store, &peer.public()).unwrap(),
        RunWriters::default(),
        "another node's key certified none of these writers"
    );
    drop(store);
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .execute(
            "UPDATE events SET provenance = 'nonsense' WHERE writer = ?1",
            [writers[0].to_string()],
        )
        .unwrap();
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let err = calls_in(&store, writers[0], &[]).unwrap_err();
    assert!(
        matches!(err, StoreError::Corrupt { .. }),
        "a log that does not read fails the read: {err}"
    );
}

#[test]
fn every_one_of_many_calls_is_paired_with_its_own_result() {
    let lines: Vec<Held> = (0..1000)
        .flat_map(|i| {
            let id = format!("t{i}");
            [
                call(2 * i + 1, &id, "check fmt"),
                result(2 * i + 2, &id, Some(json!(i % 3 == 0))),
            ]
        })
        .collect();

    let got = found(&lines, &["check fmt".to_owned()]);

    assert_eq!(got[0].len(), 1000);
    for (i, c) in (0..).zip(&got[0]) {
        assert_eq!(c.call, at(2 * i + 1));
        assert_eq!(c.passed, i % 3 != 0, "call {i} has its own result");
    }
}

/// `held` with each of `fields` set at its line's top level.
fn with(mut held: Held, fields: &Value) -> Held {
    let mut line: Value = serde_json::from_str(&held.text).unwrap();
    for (key, value) in fields.as_object().unwrap() {
        line[key] = value.clone();
    }
    held.text = line.to_string();
    held
}

/// The run [`find`] names for `lines`.
fn run_of(lines: &[Held]) -> Option<RunId> {
    find(lines.iter().map(Held::line), &[]).run
}

#[test]
fn a_writer_s_run_is_named_by_the_harness_session_and_agent_id_its_lines_carry() {
    let main = json!({"sessionId": "s"});
    let sub = json!({"sessionId": "s", "agentId": "a"});

    assert_eq!(
        run_of(&[
            with(call(1, "t", "x"), &main),
            with(result(2, "t", None), &main)
        ]),
        Some(("s".to_owned(), None))
    );
    assert_eq!(
        run_of(&[
            with(call(1, "t", "x"), &sub),
            with(result(2, "t", None), &sub)
        ]),
        Some(("s".to_owned(), Some("a".to_owned())))
    );
    for lines in [
        vec![
            with(call(1, "t", "x"), &main),
            with(result(2, "t", None), &sub),
        ],
        vec![with(call(1, "t", "x"), &main), result(2, "t", None)],
        vec![with(call(1, "t", "x"), &json!({"sessionId": ""}))],
        vec![with(
            call(1, "t", "x"),
            &json!({"sessionId": "s", "agentId": 7}),
        )],
        vec![],
    ] {
        assert_eq!(
            run_of(&lines),
            None,
            "{:?}",
            lines.iter().map(|l| &l.text).collect::<Vec<_>>()
        );
    }
}

#[test]
fn an_agent_tool_result_claims_its_agent_id_for_the_call_it_answers() {
    let agent = |seq, id: &str, result: Value| {
        with(
            Held {
                address: at(seq),
                class: Class::Result,
                text: result_text(id, None),
            },
            &json!({"toolUseResult": result}),
        )
    };
    let launch = |seq, id: &str| Held {
        text: call_text(id, "Agent", "x"),
        ..call(seq, id, "x")
    };
    let lines = [
        launch(1, "f"),
        agent(2, "f", json!({"agentId": "fg", "isAsync": false})),
        launch(3, "b"),
        agent(
            4,
            "b",
            json!({"agentId": "bg", "isAsync": true, "status": "async_launched"}),
        ),
        launch(5, "n"),
        agent(6, "n", json!({"agentId": "", "isAsync": "no"})),
        agent(7, "z", json!({"agentId": "zz"})),
        call(8, "s", "x"),
        agent(9, "s", json!({"agentId": "sh"})),
    ];

    let got = find(lines.iter().map(Held::line), &[]);

    assert_eq!(
        got.claims,
        [
            ("fg".to_owned(), "f".to_owned()),
            ("bg".to_owned(), "b".to_owned())
        ]
    );
    let background: Vec<_> = got
        .calls
        .iter()
        .map(|c| (c.tool_use_id.as_str(), c.background))
        .collect();
    assert_eq!(
        background,
        [("f", false), ("b", true), ("n", true), ("s", false)]
    );
}

#[test]
fn a_tool_result_continuing_a_subagent_names_it_whatever_the_tool_or_line() {
    let continuing = |seq, ids: &[&str], result: Value| {
        let blocks: Vec<Value> = ids
            .iter()
            .map(|id| json!({"type": "tool_result", "tool_use_id": id}))
            .collect();
        Held {
            address: at(seq),
            class: Class::Result,
            text: json!({"type": "user", "toolUseResult": result,
                "message": {"content": blocks}})
            .to_string(),
        }
    };
    let send = |seq, id: &str| Held {
        text: call_text(id, "SendMessage", "x"),
        ..call(seq, id, "x")
    };
    let lines = [
        send(1, "m"),
        continuing(
            2,
            &["m"],
            json!({"resumedAgentId": "r", "revivedAgentId": "r"}),
        ),
        send(3, "n"),
        continuing(4, &["n"], json!({"revivedAgentId": "v"})),
        send(5, "o"),
        send(6, "q"),
        continuing(7, &["o", "q"], json!({"resumedAgentId": "two"})),
        continuing(
            8,
            &["z"],
            json!({"resumedAgentId": "", "revivedAgentId": 3}),
        ),
        continuing(9, &["y"], json!("resumedAgentId")),
        continuing(
            10,
            &["x"],
            json!({"resumedAgentId": null, "revivedAgentId": null}),
        ),
    ];

    let got = find(lines.iter().map(Held::line), &[]);

    assert_eq!(
        got.continued,
        BTreeSet::from(["r".to_owned(), "two".to_owned(), "v".to_owned()])
    );
    assert!(got.claims.is_empty(), "a continuation starts no run");
    assert_eq!(
        got.unread_continued, 2,
        "an empty or non-text continuing agent id is counted, never skipped; \
         a null one is no continuation and not counted"
    );
}

#[test]
fn a_continuing_agent_id_is_read_from_a_result_line_whose_tool_result_names_no_call() {
    let line = |seq, result: Value| Held {
        address: at(seq),
        class: Class::Result,
        text: json!({"type": "user", "toolUseResult": result,
            "message": {"content": [{"type": "tool_result", "tool_use_id": ""}]}})
        .to_string(),
    };
    let lines = [
        line(1, json!({"resumedAgentId": "r"})),
        line(2, json!({"revivedAgentId": 7})),
    ];

    let got = find(lines.iter().map(Held::line), &[]);

    assert_eq!(got.continued, BTreeSet::from(["r".to_owned()]));
    assert_eq!(got.unread_continued, 1);
}

#[test]
fn a_line_of_two_tool_results_claims_no_agent_id() {
    let text = json!({"type": "user", "toolUseResult": {"agentId": "a"}, "message": {"content": [
        {"type": "tool_result", "tool_use_id": "t"},
        {"type": "tool_result", "tool_use_id": "u"}
    ]}})
    .to_string();
    let launch = |seq, id: &str| Held {
        text: call_text(id, "Agent", "x"),
        ..call(seq, id, "x")
    };
    let lines = [
        launch(1, "t"),
        launch(2, "u"),
        Held {
            address: at(3),
            class: Class::Result,
            text,
        },
    ];

    assert!(find(lines.iter().map(Held::line), &[]).claims.is_empty());
}

#[test]
fn a_tool_call_or_tool_result_line_that_is_no_json_is_counted_as_unread() {
    let unread = |text: &str, class| Held {
        address: at(2),
        class,
        text: text.to_owned(),
    };
    let lines = [
        call(1, "a", "x"),
        unread("not json", Class::Result),
        unread("[1]", Class::Call),
        unread("not json", Class::Unclassified),
    ];

    let got = find(lines.iter().map(Held::line), &[]);

    assert_eq!(
        got.unread, 2,
        "the harness_text or unparsed line is counted where it was stored"
    );
}

#[test]
fn a_replaced_key_s_runs_are_told_from_the_device_key_s_own() {
    let mut p = Process::new();
    let id = p.dir.path().join("machine-id");
    std::fs::write(&id, "first").unwrap();
    p.node_identity = Some(id.clone());
    let lines: String = testkit::transcript::pair(1, "ok")
        .unwrap()
        .iter()
        .map(|l| format!("{l}\n"))
        .collect();
    let path = p.transcript(&lines);
    let (code, _, err) = p.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();
    let before = store.ingested_runs().unwrap()[0].writer;
    drop(store);
    std::fs::write(&id, "second").unwrap();
    let (code, _, err) = p.invoke(&["counter", "ack"], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let key = p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        key::signing::DeviceKey::fetch(home.key_store().as_ref(), &key::key_store::Entry::device())
            .unwrap()
            .public()
    });
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();

    let writers = run_writers(&store, &key).unwrap();

    assert_eq!(
        writers,
        RunWriters {
            own: Vec::new(),
            replaced_key: vec![before]
        }
    );
}
