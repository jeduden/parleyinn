use regex_automata::Input;
use regex_automata::meta::Regex;
use regex_automata::nfa::thompson::DenseTransitions;
use regex_automata::util::primitives::{PatternID, SmallIndex};

use super::*;
use crate::rule::RULE_SET;
use crate::tests::Draw;

const LIMIT: usize = 10 << 20;

fn program(pattern: &str) -> Program {
    Program::new(pattern, LIMIT).unwrap()
}

/// The view of `text` a walk at `at` reads `size` bytes on from.
fn view(text: &str, at: u64, size: usize) -> View<'_> {
    let at = usize::try_from(at).unwrap();
    let from = at.saturating_sub(CONTEXT);
    let to = (at + size + CONTEXT).min(text.len());

    View {
        bytes: &text.as_bytes()[from..to],
        base: from as u64,
        end: to == text.len(),
    }
}

/// The next match of `walk` in `text`, `size` bytes of it at a time.
fn next(walk: &mut Walk<'_>, text: &str, size: usize) -> Option<(u64, u64)> {
    loop {
        if let Step::Found(found) = walk.run(view(text, walk.at(), size)) {
            return found;
        }
    }
}

/// Every match of `program` in `text`, each searched from the end of the
/// one before.
fn walked(program: &Program, text: &str, size: usize) -> Vec<(u64, u64)> {
    let mut walk = Walk::new(program, false);
    let mut out = Vec::new();
    while let Some((start, end)) = next(&mut walk, text, size) {
        out.push((start, end));
        if end == text.len() as u64 {
            break;
        }
        walk.restart(if end > start { end } else { end + 1 });
    }

    out.retain(|(start, end)| end > start);
    out
}

/// What the crate's own search finds in the whole `text`.
fn searched(regex: &Regex, text: &str) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(found) = regex.search(&Input::new(text).span(from..text.len())) {
        let (start, end) = (found.start(), found.end());
        if end > start {
            out.push((start as u64, end as u64));
            from = end;
        } else if let Some(c) = text[end..].chars().next() {
            from = end + c.len_utf8();
        } else {
            break;
        }
    }

    out
}

/// A pattern of `depth` drawn from every kind of thing the syntax has.
fn pattern(draw: &mut Draw, depth: usize) -> String {
    const ATOMS: [&str; 24] = [
        "a",
        "b",
        "é",
        "B",
        "E",
        r"\w",
        r"\s",
        "[ab]",
        "[^a]",
        ".",
        r"[\s\S]",
        r"\b",
        r"\B",
        "^",
        "$",
        r"\A",
        r"\z",
        r"(?-u:\b)",
        "(?m:^)",
        "(?m:$)",
        "(?mR:$)",
        r"\p{L}",
        r"\b{start}",
        r"\b{end-half}",
    ];
    const REPEATS: [&str; 11] = [
        "*", "+", "?", "*?", "+?", "??", "{2}", "{1,3}", "{2,}", "{0,2}?", "{2,}?",
    ];
    if depth == 0 || draw.below(4) == 0 {
        return (*draw.of(&ATOMS)).to_owned();
    }
    let one = pattern(draw, depth - 1);
    match draw.below(5) {
        0 | 1 => one + &pattern(draw, depth - 1),
        2 => format!("(?:{one}|{})", pattern(draw, depth - 1)),
        _ => format!("(?:{one}){}", draw.of(&REPEATS)),
    }
}

#[test]
fn a_walk_finds_what_the_crate_s_search_finds_however_the_text_is_cut() {
    const PARTS: [&str; 10] = ["a", "b", "é", "B", "E", " ", "\n", "_", "😀", "\r"];
    let mut draw = Draw::new(0x1234_5678_9abc_def1);
    let mut found = 0;
    for _ in 0..1500 {
        let pattern = pattern(&mut draw, 4);
        let Ok(regex) = Regex::new(&pattern) else {
            continue;
        };
        let program = program(&pattern);
        for _ in 0..4 {
            let parts = draw.below(24);
            let text: String = (0..parts).map(|_| *draw.of(&PARTS)).collect();
            let want = searched(&regex, &text);
            found += want.len();
            for size in [1, 2, 3, 7] {
                let got = walked(&program, &text, size);
                assert_eq!(got, want, "{pattern:?} in {text:?}, {size} at a time");
            }
        }
    }
    assert!(found > 2000, "{found} matches");
}

#[test]
fn an_anchored_walk_matches_only_where_the_text_starts() {
    let program = program(r"\bab+");

    assert_eq!(
        next(&mut Walk::new(&program, true), "abbb ab", 2),
        Some((0, 4))
    );
    assert_eq!(next(&mut Walk::new(&program, true), "xab ab", 2), None);
    assert_eq!(
        next(&mut Walk::new(&program, false), "xab ab", 2),
        Some((4, 6))
    );
}

#[test]
fn a_walk_past_the_end_of_the_text_finds_nothing() {
    let program = program("a*");
    let mut walk = Walk::new(&program, false);
    walk.restart(3);

    assert_eq!(walk.run(view("aa", 2, 1)), Step::Found(None));
}

#[test]
fn a_program_knows_how_long_it_matches_and_where_it_looks_around() {
    let looks = |pattern| {
        let program = program(pattern);
        (program.looks_first, program.looks_later)
    };

    assert!(program(r"ab+").exceeds(1 << 40));
    assert!(program("[a-z]{4,9}").exceeds(8) && !program("[a-z]{4,9}").exceeds(9));
    assert_eq!(looks("ab+c"), (false, false));
    assert_eq!(looks(r"\bab+"), (true, false));
    assert_eq!(looks(r"(?:a|^b)c*$"), (true, true));
    assert_eq!(looks(r"a[\s\S]*?\bb"), (false, true));
}

#[test]
fn a_pattern_that_does_not_parse_or_is_too_large_has_no_program() {
    assert!(Program::new("(", LIMIT).is_none());
    assert!(Program::new(r"\w{100}", 1 << 10).is_none());
}

#[test]
fn a_dense_state_moves_as_a_sparse_one_does() {
    let mut transitions = vec![StateID::ZERO; 256];
    transitions[usize::from(b'a')] = StateID::must(7);
    let dense = State::Dense(DenseTransitions {
        transitions: transitions.into_boxed_slice(),
    });

    assert_eq!(moved(&dense, b'a'), Some(StateID::must(7)));
    assert_eq!(moved(&dense, b'b'), None);
}

#[test]
fn a_capture_goes_on_to_its_next_state_without_a_byte() {
    let next = StateID::must(7);
    let capture = State::Capture {
        next,
        pattern_id: PatternID::ZERO,
        group_index: SmallIndex::ZERO,
        slot: SmallIndex::ZERO,
    };
    let mut onto = Vec::new();

    epsilons(&capture, false, &mut onto);

    assert_eq!(onto, [next]);
}

#[test]
fn six_rules_of_the_set_have_no_longest_match() {
    let walked: Vec<_> = RULE_SET
        .iter()
        .filter(|(_, pattern)| program(pattern).exceeds(1 << 20))
        .map(|(name, _)| *name)
        .collect();

    assert_eq!(
        walked,
        [
            "private_key",
            "anthropic_api_key",
            "openai_api_key",
            "slack_token",
            "stripe_key",
            "jwt"
        ]
    );
}
