use record::id::Seq;
use serde_json::json;

use super::*;
use crate::act::{Class, Recorded};

fn recorded(seq: u64, name: &str, content: serde_json::Value) -> Recorded {
    Recorded {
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
    ];
    for content in bad {
        assert!(pins(&[recorded(1, ADD, content)]).is_empty());
    }
}
