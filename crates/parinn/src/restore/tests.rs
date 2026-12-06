use serde_json::Value;

use super::*;

#[test]
fn the_answer_is_the_harness_s_session_start_output_carrying_the_block() {
    let answer: Value = serde_json::from_str(&answer("b")).unwrap();

    assert_eq!(
        answer["hookSpecificOutput"]["hookEventName"],
        "SessionStart"
    );
    assert_eq!(answer["hookSpecificOutput"]["additionalContext"], "b");
}
