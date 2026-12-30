use super::*;

const LINE: &str =
    r#"{"type":"user","uuid":"u1","sessionId":"parent","promptId":"p1","text":"hi"}"#;
const FORKED: &str =
    r#"{"type":"user","uuid":"u1","sessionId":"fork","promptId":"p2","text":"hi"}"#;
const OTHER: &str = r#"{"type":"user","uuid":"u1","sessionId":"fork","text":"bye"}"#;

#[test]
fn content_compares_without_the_harness_session_s_fields() {
    assert!(same_content(LINE, FORKED));
    assert!(!same_content(LINE, OTHER));
    assert!(same_content("not json", "not json"));
    assert!(!same_content("not json", LINE));
    assert!(same_content("[1]", "[1]"));
}
