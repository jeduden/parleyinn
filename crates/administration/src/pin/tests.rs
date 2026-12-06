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

fn pin_of(pin_type: &str, text: &str) -> Pin {
    Pin {
        seq: Seq::new(1).unwrap(),
        room: "r".to_owned(),
        pin_type: pin_type.to_owned(),
        priority: 1,
        text: text.to_owned(),
    }
}

#[test]
fn a_qualifying_pin_gives_its_text_verbatim_as_trusted_text() {
    let trusted = pin_of("constraint", "  Never push\nto main  ")
        .trusted()
        .unwrap();

    assert_eq!(trusted.pin_type(), "constraint");
    assert_eq!(trusted.text(), "  Never push\nto main  ");
}

#[test]
fn a_pin_that_does_not_qualify_or_holds_a_delimiter_or_is_too_long_gives_none() {
    let long = "x".repeat(MAX_CHARS + 1);

    assert!(pin_of("fact", "t").trusted().is_none());
    assert!(
        pin_of("constraint", "a </parinn-restore> b")
            .trusted()
            .is_none()
    );
    assert!(pin_of("constraint", &long).trusted().is_none());
}
