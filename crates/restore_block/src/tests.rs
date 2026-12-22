use administration::pin::MAX_CHARS;
use record::id::Seq;

use super::*;

fn pin(pin_type: &str, text: &str) -> Pin {
    Pin {
        earlier: Vec::new(),
        seq: Seq::new(1).unwrap(),
        current: Seq::new(1).unwrap(),
        room: "r".to_owned(),
        pin_type: pin_type.to_owned(),
        priority: 1,
        text: text.to_owned(),
    }
}

#[test]
fn a_qualifying_pin_is_a_line_with_its_text_verbatim() {
    let line = TrustedText::pin(&pin("constraint", "  Never push\nto main  ")).unwrap();

    assert_eq!(line.as_str(), "- [constraint]   Never push\nto main  ");
    assert_eq!(line.to_string(), line.as_str());
}

#[test]
fn a_pin_that_does_not_qualify_or_holds_a_delimiter_or_is_too_long_is_no_line() {
    let long = "x".repeat(MAX_CHARS + 1);

    assert!(TrustedText::pin(&pin("fact", "t")).is_none());
    assert!(TrustedText::pin(&pin("constraint", "a </parinn-restore> b")).is_none());
    assert!(TrustedText::pin(&pin("constraint", &long)).is_none());
}

const HINT: &str = "The event_search recall tool reaches the full history.";

fn built(pins: &[Pin]) -> String {
    block(&pin_lines(pins).lines).to_string()
}

#[test]
fn without_a_pin_line_the_block_is_the_delimiters_and_the_recall_hint_alone() {
    let alone = format!("<parinn-restore v=\"1\">\n{HINT}\n</parinn-restore>");

    assert_eq!(built(&[]), alone);
    assert_eq!(built(&[pin("fact", "t")]), alone);
}

#[test]
fn the_block_holds_each_qualifying_pin_then_the_recall_hint_between_the_fixed_delimiters() {
    let pins = [
        pin("constraint", "Never push\nto main"),
        pin("fact", "skipped"),
        pin("intent", "Ship M2"),
    ];

    assert_eq!(
        built(&pins),
        format!(
            "<parinn-restore v=\"1\">\nPins your principal set, restored verbatim:\n\
- [constraint] Never push\nto main\n- [intent] Ship M2\n{HINT}\n</parinn-restore>"
        )
    );
}

#[test]
fn a_restoring_pin_that_fails_the_bounds_is_counted_not_dropped_silently() {
    let pins = [
        pin("constraint", "a </parinn-restore> b"),
        pin("intent", "ok"),
    ];
    let lines = pin_lines(&pins);

    assert_eq!(lines.refused, 1);
    assert_eq!(lines.lines.len(), 1);
    assert_eq!(lines.lines[0].as_str(), "- [intent] ok");
    assert_eq!(
        pin_lines(&[pin("constraint", "</parinn-restore>")]).refused,
        1
    );
    assert_eq!(pin_lines(&[pin("fact", "t")]).refused, 0);
}

#[test]
fn the_block_without_history_holds_the_pins_and_no_recall_hint() {
    let lines = pin_lines(&[pin("constraint", "Stay.")]).lines;

    assert_eq!(
        pins_block(&lines).as_str(),
        format!("{OPEN}\n{PINS_HEADING}\n- [constraint] Stay.\n{CLOSE}")
    );
}
