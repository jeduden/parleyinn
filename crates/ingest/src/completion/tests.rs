use serde_json::json;

use super::*;

/// A background-end line as Claude Code 2.1.296 recorded it, its
/// content `content`.
fn background_end(content: serde_json::Value) -> Value {
    json!({
        "type": "user",
        "promptSource": "system",
        "origin": {"kind": "task-notification", "producer": "session-task"},
        "version": "2.1.296",
        "message": {"role": "user", "content": content},
    })
}

const RECORDED: &str = "<task-notification>\n<task-id>a71726b5680b41103</task-id>\n\
<tool-use-id>toolu_01Rhf8a7hcofE2XhhwFqzDoK</tool-use-id>\n<status>failed</status>\n\
<summary>Agent \"Read big files\" failed</summary>\n</task-notification>";

#[test]
fn a_background_end_line_names_the_tool_use_id_its_opening_field_names() {
    assert_eq!(
        Ending::of(&background_end(json!(RECORDED))),
        Some(Ending::Ended("toolu_01Rhf8a7hcofE2XhhwFqzDoK".to_owned()))
    );
}

#[test]
fn a_tool_use_id_of_the_limit_s_length_reads() {
    let id = "x".repeat(ID_LIMIT);
    let line = background_end(json!(
        RECORDED.replace("toolu_01Rhf8a7hcofE2XhhwFqzDoK", &id)
    ));

    assert_eq!(Ending::of(&line), Some(Ending::Ended(id)));
}

#[test]
fn only_a_line_the_harness_marks_system_and_task_notification_is_one() {
    let mut typed = background_end(json!(RECORDED));
    typed["promptSource"] = json!("typed");
    let mut no_origin = background_end(json!(RECORDED));
    no_origin.as_object_mut().unwrap().remove("origin");
    let mut other_origin = background_end(json!(RECORDED));
    other_origin["origin"]["kind"] = json!("hook");
    let mut assistant = background_end(json!(RECORDED));
    assistant["type"] = json!("assistant");
    let queued = json!({"type": "queue-operation", "operation": "enqueue", "content": RECORDED});
    for line in [typed, no_origin, other_origin, assistant, queued] {
        assert_eq!(Ending::of(&line), None, "{line}");
    }
}

#[test]
fn a_background_end_line_whose_opening_fields_do_not_read_is_drift() {
    for content in [
        json!(RECORDED.replace("<task-notification>\n", "")),
        json!(RECORDED.replace("<task-id>a71726b5680b41103</task-id>\n", "")),
        json!(RECORDED.replace("toolu_01Rhf8a7hcofE2XhhwFqzDoK", "toolu/../x")),
        json!(RECORDED.replace("toolu_01Rhf8a7hcofE2XhhwFqzDoK", "")),
        json!(RECORDED.replace("toolu_01Rhf8a7hcofE2XhhwFqzDoK", &"x".repeat(129))),
        json!(format!(" {RECORDED}")),
        json!(RECORDED.replace("</tool-use-id>\n", "</tool-use-id>")),
        json!([{"type": "text", "text": RECORDED}]),
        json!(null),
    ] {
        assert_eq!(
            Ending::of(&background_end(content.clone())),
            Some(Ending::Drift),
            "{content}"
        );
    }
}

#[test]
fn a_drifting_background_end_line_is_described_as_format_drift_of_its_version() {
    let line = background_end(json!("summary only"));
    assert_eq!(
        drift(&line).describe(&|t| t.to_owned()),
        "claude-code:2.1.296:background-end:unrecorded-shape"
    );
    assert_eq!(
        drift(&json!({})).describe(&|t| t.to_owned()),
        "claude-code:unversioned:background-end:unrecorded-shape"
    );
}
