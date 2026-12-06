use administration::pin::MAX_CHARS;
use record::id::Seq;

use super::*;

fn pin(pin_type: &str, text: &str) -> Pin {
    Pin {
        seq: Seq::new(1).unwrap(),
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

#[test]
fn no_qualifying_pin_makes_no_block() {
    assert_eq!(block(&[]), None);
    assert_eq!(block(&[pin("fact", "t")]), None);
}

#[test]
fn the_block_holds_each_qualifying_pin_between_the_fixed_delimiters() {
    let pins = [
        pin("constraint", "Never push\nto main"),
        pin("fact", "skipped"),
        pin("intent", "Ship M2"),
    ];

    assert_eq!(
        block(&pins).unwrap().as_str(),
        "<parinn-restore>\nPins your principal set, restored verbatim:\n\
- [constraint] Never push\nto main\n- [intent] Ship M2\n</parinn-restore>"
    );
}
