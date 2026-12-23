use std::io::Cursor;

use super::*;
use crate::windows::Windows;

const CHUNKING: Chunking = Chunking {
    chunk: 16,
    overlap: 32,
};

/// `text` redacted a few bytes at a time under `pattern`, with what one
/// pass leaves in doubt.
fn pass(pattern: &str, text: &str) -> (String, Vec<String>, Vec<Doubt>) {
    let redactor = Redactor::new(&[pattern.to_owned()]).unwrap().0;
    let mut source = Cursor::new(text.as_bytes().to_vec());
    let mut windows = Windows::new(&mut source, false, 0, 64);
    let mut far = Far::new(&redactor.rules, CHUNKING.overlap).unwrap();
    far.find(&mut windows).unwrap();
    let mut stretch = Stretch::new(&redactor, &far, CHUNKING);
    let mut out = String::new();
    let emit = &mut |part: &str| {
        out.push_str(part);
        Ok(())
    };
    for part in text.as_bytes().chunks(7) {
        stretch.push(part, emit).unwrap();
    }
    stretch.finish(emit).unwrap();
    let Stretch { rules, doubts, .. } = stretch;

    (out, rules, doubts)
}

#[test]
fn a_far_match_is_passed_by_and_its_marker_written_where_it_starts() {
    let text = format!("a BEGIN{}END b", "x ".repeat(200));

    let (out, rules, doubts) = pass("BEGIN[^E]*END", &text);

    assert_eq!(out, "a [REDACTED:extra_pattern_1] b");
    assert_eq!(rules, ["extra_pattern_1"]);
    assert_eq!(doubts, []);
}

#[test]
fn matches_that_overlap_are_one_marker_of_the_first() {
    let key = "-----BEGIN PRIVATE KEY-----";
    let text = format!("a BEGIN{}{key}END{}", "x ".repeat(90), "k ".repeat(90));

    let (out, rules, _) = pass("BEGIN[^E]*BEGIN[^D]*END", &text);

    assert_eq!(out, "a [REDACTED:extra_pattern_1]");
    assert_eq!(rules, ["extra_pattern_1"]);
}

#[test]
fn a_stretch_written_before_its_end_was_known_is_in_doubt() {
    let text = format!("{} ACME {}", "word ".repeat(40), "word ".repeat(40));

    let (out, _, doubts) = pass("ACME", &text);

    assert_eq!(out, text.replace("ACME", "[REDACTED:extra_pattern_1]"));
    let whole = Doubt {
        from: 0,
        to: 201,
        cuts: Vec::new(),
        rule: None,
        short: None,
    };
    assert_eq!(doubts, [whole]);
}

#[test]
fn a_rule_that_may_match_from_a_cut_past_the_buffer_is_in_doubt() {
    let text = format!("ACMExoxb-{} tail", "k".repeat(300));

    let (out, _, doubts) = pass("ACME", &text);

    assert!(out.starts_with("[REDACTED:extra_pattern_1]xoxb-"), "{out}");
    let slack = doubts.iter().find(|doubt| doubt.rule == Some(5)).unwrap();
    assert_eq!((slack.from, slack.to), (4, text.len() as u64));
}
