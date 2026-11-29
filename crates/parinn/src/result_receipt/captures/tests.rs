use record::digest::Digest;
use record::id::{Seq, WriterId};
use serde_json::{Value, json};

use super::*;
use crate::tests::{DEV, Process};

fn at(seq: u64) -> Address {
    let writer = WriterId::parse(&Digest::of(&[b"w"]).to_hex()).unwrap();
    Address::new(writer, Seq::new(seq).unwrap())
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
fn each_command_takes_its_latest_call_with_the_result_that_answers_it() {
    let lines = [
        call(1, "a", "check fmt"),
        result(2, "a", Some(json!(true))),
        call(3, "b", "check fmt"),
        result(4, "b", None),
        call(5, "c", "check lint"),
        result(6, "c", Some(json!(true))),
    ];
    let commands = ["check fmt", "check lint", "check test"].map(str::to_owned);

    let got = captures(&lines, &commands);

    assert_eq!(
        got,
        [
            Some(Capture {
                call: at(3),
                result: at(4),
                passed: true
            }),
            Some(Capture {
                call: at(5),
                result: at(6),
                passed: false
            }),
            None,
        ]
    );
}

#[test]
fn a_command_must_match_byte_for_byte() {
    let lines = [call(1, "a", "check fmt "), result(2, "a", None)];

    assert_eq!(captures(&lines, &["check fmt".to_owned()]), [None]);
}

#[test]
fn a_latest_call_without_one_result_is_no_capture_even_after_an_earlier_one() {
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

    for lines in [&unanswered[..], &answered_twice[..]] {
        assert_eq!(captures(lines, &["check fmt".to_owned()]), [None]);
    }
}

#[test]
fn only_lines_classed_as_a_tool_call_or_a_bash_result_count() {
    let mut not_a_call = call(1, "a", "check fmt");
    not_a_call.provenance = Provenance::HarnessText;
    let mut other_tool = result(2, "a", None);
    other_tool.provenance = Provenance::ToolResult("Read".to_owned());
    let lines = [
        not_a_call,
        call(3, "b", "check fmt"),
        other_tool,
        result(4, "a", None),
    ];

    assert_eq!(captures(&lines, &["check fmt".to_owned()]), [None]);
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
fn the_run_s_lines_are_read_from_the_record_with_their_class() {
    let mut pair = testkit::transcript::pair(1, "ok").unwrap();
    pair[0]["message"]["content"][0]["input"]["command"] = json!("check fmt");
    pair[1]["message"]["content"][0]["is_error"] = json!(false);
    let p = ingested(&pair);
    let store = Store::open_read_only(&p.parinn_home().join("store.db")).unwrap();

    let lines = run_lines(&store, "t").unwrap().unwrap();

    assert_eq!(lines.len(), 2, "the unparsed line is left out");
    assert_eq!(lines[0].provenance, Provenance::ToolCall);
    assert_eq!(lines[1].provenance, Provenance::ToolResult(BASH.to_owned()));
    assert_eq!(lines[0].address.seq.get() + 1, lines[1].address.seq.get());
    let got = captures(&lines, &["check fmt".to_owned()]);
    assert_eq!(
        got[0].map(|c| (c.result, c.passed)),
        Some((lines[1].address, true))
    );
    assert_eq!(run_lines(&store, "other").unwrap(), None);
}
