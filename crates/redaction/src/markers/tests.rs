use super::*;
use crate::rule::rule_set;

/// A match of the rule set's `rule` from `start` to `end`.
fn at(start: u64, end: u64, rule: usize) -> Match {
    Match { start, rule, end }
}

/// What `pieces` of a text, one after the other, are written as with the
/// markers of `found`, and the rules of those.
fn written(pieces: &[&str], decoded: bool, found: &[Match]) -> (String, RuleNames) {
    let set = rule_set().unwrap();
    let mut markers = Markers::new(&set, found);
    let (mut out, mut rules) = (String::new(), RuleNames::default());
    let text = pieces.concat();
    while let Some(rest) = text.get(index(markers.at())..).filter(|r| !r.is_empty()) {
        // The piece that holds the place it goes on from, from there on.
        let mut past = 0;
        let past = pieces.iter().map(|p| {
            past += p.len();
            past
        });
        let past = past.into_iter().find(|p| *p > index(markers.at())).unwrap();
        let piece = &rest[..past - index(markers.at())];
        markers.write(piece, decoded, &mut out, &mut rules);
    }

    (out, rules)
}

#[test]
fn each_match_is_its_marker_and_what_stands_around_it_stays() {
    let found = [at(2, 5, 1), at(5, 7, 0), at(9, 10, 8)];
    let want = "ab[REDACTED:aws_access_key][REDACTED:private_key]hi[REDACTED:jwt]";

    let (text, rules) = written(&["abcdefghij"], false, &found);

    assert_eq!(text, want);
    assert_eq!(rules, ["aws_access_key", "private_key", "jwt"]);
}

#[test]
fn a_text_taken_a_piece_at_a_time_is_written_as_it_is_at_once() {
    let text = "abcdefghij";
    let found = [at(0, 1, 1), at(3, 8, 2)];
    let whole = written(&[text], false, &found);

    for cut in 1..text.len() {
        for again in cut..text.len() {
            let pieces = [&text[..cut], &text[cut..again], &text[again..]];
            assert_eq!(written(&pieces, false, &found), whole, "{pieces:?}");
        }
    }
}

#[test]
fn what_stands_around_a_match_is_escaped_when_it_was_decoded() {
    let found = [at(2, 4, 1)];

    let (text, _) = written(&["\"\nkk\\é"], true, &found);

    assert_eq!(text, "\\\"\\n[REDACTED:aws_access_key]\\\\é");
    assert_eq!(written(&["\"\n"], true, &[]).0, "\\\"\\n");
    assert_eq!(written(&["\"\n"], false, &[]).0, "\"\n");
}
