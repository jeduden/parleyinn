use std::io::Cursor;

use super::*;
use crate::rule::tests::unwalkable;

/// A buffer that holds a match of 8 bytes and is searched every 16.
const CHUNKING: Chunking = Chunking {
    chunk: 16,
    overlap: 8,
};

/// A redactor of `patterns` alone.
fn redactor(patterns: &[&str]) -> Redactor {
    let rules = patterns.iter().map(|p| RedactionRule::new("rule", p));

    Redactor {
        rules: rules.collect::<Result<_, _>>().unwrap(),
    }
}

fn source(text: &str) -> Cursor<Vec<u8>> {
    Cursor::new(text.as_bytes().to_vec())
}

/// The match of the rule `rule` from `start` to `end`.
fn at(start: u64, end: u64, rule: usize) -> Match {
    Match { start, rule, end }
}

/// Every match of `patterns` in `text`, read a few bytes at a time.
fn found(patterns: &[&str], text: &str) -> Result<Vec<Match>, Halt> {
    let mut source = source(text);
    let mut windows = Windows::new(&mut source, false, 0, CHUNKING.chunk);

    every_match(&redactor(patterns), &mut windows, CHUNKING)
}

#[test]
fn a_match_is_found_however_far_apart_it_starts_and_ends() {
    let text = format!("a BEGIN{}END BEGINEND b", "x ".repeat(100));

    let matches = found(&["BEGIN[^E]*END", "BEGIN", "b$"], &text).unwrap();

    assert_eq!(matches, [at(2, 210, 0), at(211, 219, 0), at(220, 221, 2)]);
    assert_eq!(found(&["no"], &text).unwrap(), []);
    assert_eq!(found(&["no"], "").unwrap(), []);
}

#[test]
fn matches_that_overlap_are_one_of_the_first_whichever_way_they_are_found() {
    let far = "- ".repeat(30);
    let text = format!("aBEGIN{far}abEND{far}bEND aabEND");

    let matches = found(&["ab", "BEGIN[^b]*b", "bEND"], &text).unwrap();

    assert_eq!(matches, [at(1, 71, 1), at(131, 135, 2), at(137, 142, 0)]);
}

/// Every match of `patterns` in `text`, held whole.
fn held(patterns: &[&str], text: &str) -> Vec<Match> {
    let mut allowance = text.len() as u64 * SCAN_LIMIT_FACTOR;
    let mut found = Vec::new();
    let read = redactor(patterns).find(text, 0, &mut allowance, (usize::MAX, &mut found));
    read.unwrap();
    found.sort_unstable();

    found
}

#[test]
fn a_stretch_between_two_matches_is_a_text_of_its_own_whatever_its_length() {
    let patterns = ["ACME", r"\Ak+", r"k+\z", r"\Aj", r"j\z", r"\bk\b"];

    // A buffer holds the first two, not the others.
    for n in [1, 9, 20, 100] {
        let fill = "k-j ".repeat(n);
        let text = format!("jkk{fill}kACMEkk{fill}jACMEj{fill}kkjk");

        let matches = found(&patterns, &text).unwrap();

        assert_eq!(matches, held(&patterns, &text), "{n}");
        // The two, two at each end of three stretches, or one that takes
        // all of what is left of one, and each `k` alone.
        assert!(matches.len() >= 3 * n + 8, "{n}: {}", matches.len());
    }
}

#[test]
fn a_stretch_a_match_leaves_is_scanned_in_turn() {
    // Each `q` matches only once the one after it is cut off.
    for tail in [1, 100] {
        let text = format!("{}qqqq{}ACME", "- ".repeat(tail), "ACME".repeat(5));

        let matches = found(&[r"q\z", "ACME"], &text).unwrap();

        assert_eq!(matches.len(), 10);
        assert_eq!(matches, held(&[r"q\z", "ACME"], &text));
    }
}

/// A search under `patterns` in a text of `length` bytes.
fn finder(redactor: &Redactor, length: usize) -> Finder<'_> {
    Finder::new(redactor, CHUNKING, length as u64).unwrap()
}

#[test]
fn only_a_rule_that_looks_around_is_asked_in_a_stretch_between_two_matches() {
    let redactor = redactor(&["a", "a+", r"\ba", r"\ba+", r"a\b", r"a+\b"]);
    let finder = finder(&redactor, 5);
    let near = |whole| finder.near(whole).collect::<Vec<_>>();
    let far = |whole| finder.far(whole).into_iter().map(|(rule, _)| rule);

    assert_eq!(near(true), [0, 2, 4]);
    assert_eq!(near(false), [2, 4]);
    assert_eq!(far(true).collect::<Vec<_>>(), [1, 3, 5]);
    assert_eq!(far(false).collect::<Vec<_>>(), [3, 5]);
    assert_eq!(finder.asked(true).count(), 6);
}

#[test]
fn a_rule_that_looks_only_where_a_match_starts_is_walked_from_a_stretch_s_start_alone() {
    let redactor = redactor(&[r"\ba+"]);
    let mut source = source("aaa aa");
    let mut windows = Windows::new(&mut source, false, 0, 16);
    let mut finder = finder(&redactor, 6);

    let whole = finder.walk(&mut windows, (1, 6), true).unwrap();
    let stretch = finder.walk(&mut windows, (1, 6), false).unwrap();

    assert_eq!(whole, [at(1, 3, 0), at(4, 6, 0)]);
    assert_eq!(stretch, [at(1, 3, 0)]);
}

/// From each `q` it reads to the end of the text, and matches the `q`.
const FAR_END: &str = "q(?:[^!]*!)?";

#[test]
fn a_walk_goes_back_to_where_the_match_before_ended() {
    let text = format!("qq {}zz qqqqqqqqqq", "- ".repeat(60));

    let matches = found(&[FAR_END, "zz q+"], &text).unwrap();

    assert_eq!(matches, [at(0, 1, 0), at(1, 2, 0), at(123, 136, 1)]);
}

#[test]
fn a_walk_goes_on_past_a_place_a_rule_matches_nothing_at() {
    let text = format!("éaab{}é aaa", "- ".repeat(60));

    let matches = found(&["a*"], &text).unwrap();

    assert_eq!(matches, [at(2, 4, 0), at(128, 131, 0)]);
    assert_eq!(matches, held(&["a*"], &text));
}

#[test]
fn a_rule_that_reads_the_same_text_again_and_again_halts() {
    let text = "q".repeat(300);

    assert_eq!(held(&[FAR_END], &text).len(), 300);
    assert!(matches!(found(&[FAR_END], &text), Err(Halt::Limited)));
}

#[test]
fn scans_that_read_more_than_they_may_halt() {
    let mut left = 5;

    assert!(takes(&mut left, 5).is_ok() && left == 0);
    assert!(matches!(takes(&mut left, 1), Err(Halt::Limited)));
    // Held in one buffer, and a stretch too long for one.
    for text in [
        "q".repeat(30),
        format!("{}{}", "- ".repeat(90), "q".repeat(9)),
    ] {
        assert!(matches!(found(&[r"q\z"], &text), Err(Halt::Limited)));
    }
}

#[test]
fn more_matches_than_are_held_at_a_time_halt() {
    // Those of a walk, those in the buffer, and those of stretches: `\ba`
    // matches the first `a`, then again where each stretch left after a
    // match starts, a text of its own as in [`Redactor::find`].
    for (pattern, text) in [("a+", "a a a a"), ("a", "a a a a"), (r"\ba", "aaaa")] {
        let redactor = redactor(&[pattern]);
        let scan = |most| {
            let mut source = source(text);
            let mut windows = Windows::new(&mut source, false, 0, 16);
            let mut finder = finder(&redactor, text.len());
            assert_eq!(finder.most, MOST_MATCHES);
            finder.most = most;
            let length = text.len() as u64;
            let done = finder.scan(&mut windows, (0, length), true);
            done.map(|()| finder.found.len())
        };

        assert!(matches!(scan(4), Ok(4)), "{pattern}");
        assert!(matches!(scan(3), Err(Halt::Limited)), "{pattern}");
    }
}

#[test]
fn a_search_holds_less_than_sec_05_allows() {
    let Chunking { chunk, overlap } = Chunking::default();
    let matches = MOST_MATCHES * size_of::<Match>();
    // A name takes 32 bytes of the heap at most.
    let names = MOST_MATCHES * (size_of::<String>() + 32);

    // A stretch as long as is redacted whole, the overlap past it and one
    // chunk more.
    let buffer = 2 * chunk + 3 * overlap;
    assert!(buffer + 2 * matches < 24 << 20, "found");
    assert!(matches + names < 24 << 20, "named");
}

#[test]
fn a_rule_that_cannot_be_walked_halts_at_the_scan_limit() {
    let mut redactor = redactor(&["a"]);
    redactor.rules.push(unwalkable());

    let finder = Finder::new(&redactor, CHUNKING, 9);

    assert!(matches!(finder, Err(Halt::Limited)));
}

/// A buffer for the part `part` that holds nothing yet.
fn buffer(part: ByteSpan) -> Buffer {
    Buffer {
        part,
        searched: Vec::new(),
        far: Vec::new().into_iter().peekable(),
        bytes: Vec::new(),
        base: part.0,
        last: None,
    }
}

#[test]
fn a_buffer_takes_what_windows_hold_of_its_part_once() {
    let mut buffer = buffer((3, 14));

    for (base, bytes) in [(0, "0123456789"), (6, "6789abcdef")] {
        buffer.take(&Window {
            bytes: bytes.as_bytes().to_vec(),
            base,
            end: false,
        });
    }

    assert_eq!(buffer.bytes, b"3456789abcd");
    assert_eq!(buffer.past(), 14);
}

#[test]
fn a_stretch_starts_where_the_last_match_ends_or_the_part_starts() {
    let mut buffer = buffer((3, 14));
    assert_eq!(buffer.cut(), 3);

    buffer.last = Some(at(5, 9, 0));

    assert_eq!(buffer.cut(), 9);
}

#[test]
fn the_matches_of_walks_and_those_in_the_buffer_are_taken_in_order_up_to_the_limit() {
    let mut buffer = buffer((0, 99));
    let far = vec![at(1, 9, 1), at(4, 5, 0), at(6, 9, 2), at(8, 9, 1)];
    buffer.far = far.into_iter().peekable();
    let near = vec![at(1, 2, 0), at(4, 9, 1), at(7, 8, 0)];
    let mut near = near.into_iter().peekable();

    let next = std::iter::from_fn(|| buffer.next(&mut near, 8));

    let want = [(1, 0), (1, 1), (4, 0), (4, 1), (6, 2), (7, 0)];
    assert_eq!(next.map(|m| (m.start, m.rule)).collect::<Vec<_>>(), want);
    assert_eq!(buffer.far.next(), Some(at(8, 9, 1)));
}

#[test]
fn a_scene_stops_a_character_before_the_buffer_s_end_unless_the_part_ends() {
    let bounds = |text, overlap, end| {
        let scene = Scene::new(text, 0, overlap, end);
        (scene.stop, scene.limit)
    };

    assert_eq!(bounds("abcdefgh", 3, false), (7, 4));
    assert_eq!(bounds("abécdéé", 1, false), (8, 6), "at characters");
    assert_eq!(bounds("abc", 3, false), (2, 0));
    assert_eq!(bounds("abcdefgh", 3, true), (8, 8));
}

#[test]
fn a_scene_keeps_the_stretch_since_the_last_match_while_it_is_short() {
    let scene = Scene::new("abécdefghij", 100, 3, false);
    assert_eq!(scene.limit, 8);

    // The character before it is kept too.
    assert_eq!(scene.read(105, 3), 4);
    assert_eq!(scene.read(104, 4), 2);
    assert_eq!(scene.read(100, 8), 0);
    // Too long, begun before the buffer, or past the limit.
    assert_eq!(scene.read(104, 3), 7);
    assert_eq!(scene.read(90, 100), 7);
    assert_eq!(scene.read(110, 3), 7);
}

#[test]
fn a_stretch_no_buffer_holds_is_left_as_a_part() {
    let redactor = redactor(&[r"k\z"]);
    let mut finder = finder(&redactor, 20);
    let scene = Scene::new("abk ab", 10, 1, true);

    finder.leave(scene, (10, 13)).unwrap();
    finder.leave(scene, (9, 13)).unwrap();

    assert_eq!(finder.found, [at(12, 13, 0)]);
    assert_eq!(finder.parts, [(9, 13)]);
    finder.allowance = 2;
    assert!(matches!(finder.leave(scene, (10, 13)), Err(Halt::Limited)));
}
