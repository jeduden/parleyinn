//! Completion events (REC-28): ingest records one only from a
//! background-end line, in the device seat, naming that line's address
//! and the tool-use id its opening field names.

use super::*;
use key::random::OsEntropy;
use record::event::EventKind;
use serde_json::json;
use store::Store;
use testkit::TempDir;

/// A background-end line ending `tool_use_id`, as Claude Code 2.1.296
/// records it; `opens` is false for one whose opening fields do not read.
pub(super) fn background_end(tool_use_id: &str, opens: bool) -> String {
    let content = if opens {
        format!(
            "<task-notification>\n<task-id>a71726b5680b41103</task-id>\n\
             <tool-use-id>{tool_use_id}</tool-use-id>\n<status>completed</status>\n\
             <summary>done</summary>\n</task-notification>"
        )
    } else {
        "<summary>done</summary>".to_owned()
    };
    let line = json!({
        "type": "user", "promptSource": "system", "version": "2.1.296",
        "origin": {"kind": "task-notification", "producer": "session-task"},
        "message": {"role": "user", "content": content},
    });
    format!("{line}\n")
}

#[test]
fn a_background_end_line_records_a_completion_event_naming_its_line_and_call() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let queued = json!({"type": "queue-operation", "operation": "enqueue",
        "content": background_end("toolu_q", true)});
    let typed = background_end("toolu_t", true).replace("\"system\"", "\"typed\"");
    let text = [
        format!("{queued}\n"),
        typed,
        background_end("toolu_1", true),
        background_end("toolu_2", false),
    ]
    .concat();
    let path = dir.path().join("s1.jsonl");
    std::fs::write(&path, &text).unwrap();

    let ingested = ingest_with(
        &home,
        &path,
        &redactor(),
        &Inputs::default(),
        &mut OsEntropy,
    )
    .unwrap();

    let store = Store::open(&home.store()).unwrap();
    let node = administration::node::Node::find(&home, &store).unwrap();
    let ended: Vec<(String, String)> = store
        .log(node.device_writer())
        .unwrap()
        .iter()
        .filter(|e| e.link.header.kind == EventKind::CompletionEvent)
        .map(|e| {
            assert_eq!(
                e.link.header.provenance,
                record::event::Provenance::Structural
            );
            let c = e.content.as_ref().unwrap();
            (
                c["event"].as_str().unwrap().to_owned(),
                c["tool_use_id"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let line = store.log(ingested.writer).unwrap()[2].link.header.address;
    assert_eq!(ended, [(line.to_string(), "toolu_1".to_owned())]);
    assert!(
        ingested
            .drifts
            .contains(&"claude-code:2.1.296:background-end:unrecorded-shape".to_owned()),
        "{:?}",
        ingested.drifts
    );
    verifies(&home);
}
