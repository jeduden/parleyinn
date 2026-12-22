use ingest::run::RunKey;
use ingest::spans::Start;
use record::id::{Seq, WriterId};

use super::*;

fn span(closed: bool) -> Span {
    Span {
        run: RunKey {
            agent_id: Some("a\u{1b}".to_owned()),
            harness_session: "s".to_owned(),
        },
        writer: WriterId::derive(&[1; 32]),
        from: Seq::FIRST,
        to: Seq::new(3).unwrap(),
        start: Start::UserTurn,
        closed,
    }
}

#[test]
fn each_span_is_shown_with_its_range_start_and_state() {
    let writer = WriterId::derive(&[1; 32]);

    let text = shown(&[span(true), span(false)], false);

    assert!(!text.contains('\u{1b}'), "{text}");
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines[0].ends_with(&format!("{writer}:1-3 user_turn closed")),
        "{text}"
    );
    assert!(lines[1].ends_with("user_turn open"), "{text}");
    assert_eq!(shown(&[], false), "no span is recorded");
    let json: serde_json::Value = serde_json::from_str(&shown(&[span(true)], true)).unwrap();
    assert_eq!(json["spans"][0]["from"], format!("{writer}:1"));
    assert_eq!(json["spans"][0]["to"], format!("{writer}:3"));
    assert_eq!(json["spans"][0]["closed"], true);
}
