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

/// The candidate whose call is event `call` and result event `result`.
fn candidate(call: u64, result: u64, passed: bool) -> CheckEvents {
    CheckEvents {
        call: at(call),
        result: at(result),
        passed,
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

fn call(seq: u64, id: &str, command: &str) -> Line {
    Line {
        address: at(seq),
        provenance: Provenance::ToolCall,
        text: call_text(id, BASH, command),
    }
}

fn result(seq: u64, id: &str, is_error: Option<Value>) -> Line {
    Line {
        address: at(seq),
        provenance: Provenance::ToolResult(BASH.to_owned()),
        text: result_text(id, is_error),
    }
}

#[test]
fn a_call_is_read_from_its_structural_fields_alone() {
    assert_eq!(
        calls(&call_text("t1", BASH, "x.sh a")),
        [("t1".to_owned(), "x.sh a".to_owned())]
    );
    for text in [
        call_text("t1", "Read", "x.sh a"),
        call_text("", BASH, "x.sh a"),
        json!({"type": "assistant", "message": {"content": [
            {"type": "tool_use", "id": "t1", "name": BASH, "input": {"cmd": "x"}}
        ]}})
        .to_string(),
        json!({"type": "assistant", "message": {"content": [
            {"type": "text", "id": "t1", "name": BASH, "input": {"command": "x"}}
        ]}})
        .to_string(),
        result_text("t1", None),
        "not json".to_owned(),
        json!({"type": "assistant", "message": {"content": "x"}}).to_string(),
        json!([1]).to_string(),
    ] {
        assert!(calls(&text).is_empty(), "{text}");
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
    let no_id = json!({"type": "user", "message": {"content": [{"type": "tool_result"}]}});
    assert!(results(&no_id.to_string()).is_empty());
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

    let got = find(&lines, &commands);

    assert_eq!(
        got,
        [
            vec![candidate(1, 2, false), candidate(3, 4, true)],
            vec![candidate(5, 6, false)],
            vec![],
        ]
    );
}

#[test]
fn a_command_must_match_byte_for_byte() {
    let lines = [call(1, "a", "check fmt "), result(2, "a", None)];

    assert_eq!(find(&lines, &["check fmt".to_owned()]), [vec![]]);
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
        find(&unanswered, &["check fmt".to_owned()]),
        [vec![candidate(1, 2, true)]]
    );
    assert_eq!(find(&answered_twice, &["check fmt".to_owned()]), [vec![]]);
}

#[test]
fn a_result_in_another_writer_s_log_never_answers_a_call() {
    let mut elsewhere = result(2, "a", None);
    elsewhere.address = in_writer(b"other", 2);
    let lines = [call(1, "a", "check fmt"), elsewhere];

    assert_eq!(find(&lines, &["check fmt".to_owned()]), [vec![]]);
}

#[test]
fn only_lines_classed_as_a_tool_call_or_a_bash_result_count() {
    let mut not_a_call = call(1, "a", "check fmt");
    not_a_call.provenance = Provenance::HarnessText;
    let mut other_tool = result(4, "b", None);
    other_tool.provenance = Provenance::ToolResult("Read".to_owned());
    // Each excluded line is the only one of its kind for its command, so
    // without its class's filter the command would find a candidate.
    let lines = [
        not_a_call,
        result(2, "a", None),
        call(3, "b", "check lint"),
        other_tool,
    ];
    let commands = ["check fmt", "check lint"].map(str::to_owned);

    assert_eq!(find(&lines, &commands), [vec![], vec![]]);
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
fn only_the_writers_of_this_node_s_own_ingested_runs_are_read() {
    let mut pair = testkit::transcript::pair(1, "ok").unwrap();
    pair[0]["message"]["content"][0]["input"]["command"] = json!("check fmt");
    pair[1]["message"]["content"][0]["is_error"] = json!(false);
    let p = ingested(&pair);
    let key = p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        key::signing::DeviceKey::fetch(home.key_store().as_ref(), &key::key_store::Entry::device())
            .unwrap()
            .public()
    });
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();

    let writers = own_run_writers(&store, &key).unwrap();

    let runs: Vec<WriterId> = store
        .ingested_runs()
        .unwrap()
        .iter()
        .map(|r| r.writer)
        .collect();
    assert_eq!(writers, runs, "the device seat is no run of this node's");
    let got = writer_candidates(&store, writers[0], &["check fmt".to_owned()]).unwrap();
    assert_eq!(got[0].len(), 1);
    let found = got[0][0];
    assert_eq!(found.call.seq.get() + 1, found.result.seq.get());
    assert!(found.passed);
    let peer = key::signing::DeviceKey::from_seed(&"09".repeat(32)).unwrap();
    assert_eq!(
        own_run_writers(&store, &peer.public()).unwrap(),
        [],
        "under another node's key the same writers read peer"
    );
}

#[test]
fn every_one_of_many_calls_is_paired_with_its_own_result() {
    let lines: Vec<Line> = (0..1000)
        .flat_map(|i| {
            let id = format!("t{i}");
            [
                call(2 * i + 1, &id, "check fmt"),
                result(2 * i + 2, &id, None),
            ]
        })
        .collect();

    let got = find(&lines, &["check fmt".to_owned()]);

    assert_eq!(got[0].len(), 1000);
    assert!(
        got[0]
            .iter()
            .all(|c| c.result.seq.get() == c.call.seq.get() + 1)
    );
}
