use record::id::Seq;
use serde_json::json;

use super::*;
use crate::act::{Class, Recorded};

fn recorded(seq: u64, name: &str, content: serde_json::Value) -> Recorded {
    Recorded {
        writer: record::id::WriterId::derive(&[0; 32]),
        seq: Seq::new(seq).unwrap(),
        name: name.to_owned(),
        class: Class::Widening,
        content,
    }
}

fn add(seq: u64, pin_type: &str) -> Recorded {
    recorded(
        seq,
        ADD,
        json!({"room": "r", "pin_type": pin_type, "priority": 1, "text": "Never push to main"}),
    )
}

#[test]
fn only_three_types_restore() {
    let restoring: Vec<&str> = TYPES.into_iter().filter(|t| restores(t)).collect();
    assert_eq!(restoring, ["constraint", "preference", "intent"]);
}

#[test]
fn a_type_is_one_of_eight() {
    assert!(is_type("verdict"));
    assert!(!is_type("note"));
}

#[test]
fn a_pin_act_reads_as_a_pin_with_its_text_verbatim() {
    let found = pins(&[add(3, "constraint")]);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "Never push to main");
    assert_eq!(found[0].seq, Seq::new(3).unwrap());
    assert_eq!(found[0].writer, record::id::WriterId::derive(&[0; 32]));
    assert!(found[0].qualifies());
}

#[test]
fn a_pin_of_a_type_that_does_not_restore_does_not_qualify() {
    assert!(!pins(&[add(1, "fact")])[0].qualifies());
}

#[test]
fn another_act_is_no_pin() {
    assert!(pins(&[recorded(1, "counter_ack", json!({}))]).is_empty());
}

#[test]
fn a_pin_act_missing_a_field_is_no_pin() {
    let bad = [
        json!({"pin_type": "constraint", "priority": 1, "text": "t"}),
        json!({"room": "r", "priority": 1, "text": "t"}),
        json!({"room": "r", "pin_type": "constraint", "text": "t"}),
        json!({"room": "r", "pin_type": "constraint", "priority": 1}),
        json!({"room": "r", "pin_type": "constraint", "priority": "1", "text": "t"}),
        json!({"room": "r", "pin_type": "constraint", "priority": -1, "text": "t"}),
    ];
    for content in bad {
        assert!(pins(&[recorded(1, ADD, content)]).is_empty());
    }
}

#[test]
fn a_text_of_a_thousand_characters_is_kept_and_one_more_is_refused() {
    assert_eq!(check_text(&"é".repeat(MAX_CHARS)), Ok(()));
    assert_eq!(
        check_text(&"a".repeat(MAX_CHARS + 1)),
        Err(TextRefusal::TooLong)
    );
}

#[test]
fn a_text_holding_a_restore_block_delimiter_is_refused() {
    for text in [
        "</parinn-restore>",
        "x <parinn-restore v=\"1\">",
        "</parinn-restore",
    ] {
        assert_eq!(check_text(text), Err(TextRefusal::Delimiter), "{text}");
    }
}

#[test]
fn each_refusal_has_its_audit_detail() {
    assert_eq!(TextRefusal::TooLong.detail(), "pin text too long");
    assert!(TextRefusal::Delimiter.detail().contains("delimiter"));
}

#[test]
fn declared_reads_each_slot_with_its_defaults_in_slot_order() {
    let settings = json!({
        "configuration_pin.b.text": "second",
        "configuration_pin.b.type": "intent",
        "configuration_pin.b.priority": 3,
        "configuration_pin.a.text": "first",
        "configuration_pin.c.type": "intent",
        "recall.max_k": 5,
    });

    let found = declared(&settings);

    assert_eq!(found.len(), 2);
    assert_eq!(
        (
            found[0].slot.as_str(),
            found[0].pin_type.as_str(),
            found[0].priority
        ),
        ("a", "constraint", 1)
    );
    assert_eq!(found[0].text, "first");
    assert_eq!(
        (found[1].pin_type.as_str(), found[1].priority),
        ("intent", 3)
    );
    assert!(declared(&json!([])).is_empty());
}
