use administration::pin::Pin;
use record::id::Seq;
use serde_json::Value;

use super::*;

fn trusted(pin_type: &str, text: &str) -> TrustedText {
    Pin {
        seq: Seq::new(1).unwrap(),
        room: "r".to_owned(),
        pin_type: pin_type.to_owned(),
        priority: 1,
        text: text.to_owned(),
    }
    .trusted()
    .unwrap()
}

#[test]
fn no_pins_make_no_block() {
    assert_eq!(block(&[]), None);
}

#[test]
fn the_block_holds_each_pin_verbatim_between_the_fixed_delimiters() {
    let pins = [
        trusted("constraint", "Never push\nto main"),
        trusted("intent", "Ship M2"),
    ];

    assert_eq!(
        block(&pins).unwrap(),
        "<parinn-restore>\nPins your principal set, restored verbatim:\n\
- [constraint] Never push\nto main\n- [intent] Ship M2\n</parinn-restore>"
    );
}

#[test]
fn the_answer_is_the_harness_s_session_start_output_carrying_the_block() {
    let answer: Value = serde_json::from_str(&answer("b")).unwrap();

    assert_eq!(
        answer["hookSpecificOutput"]["hookEventName"],
        "SessionStart"
    );
    assert_eq!(answer["hookSpecificOutput"]["additionalContext"], "b");
}
