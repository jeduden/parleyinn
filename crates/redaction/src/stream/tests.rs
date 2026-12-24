use std::io::{Cursor, Read, Seek, SeekFrom};

use super::*;
use crate::find::MOST_MATCHES;

const AWS: &str = "AKIAIOSFODNN7EXAMPLE";

fn redactor(extra: &[&str]) -> Redactor {
    let extra: Vec<String> = extra.iter().map(|p| (*p).to_owned()).collect();
    Redactor::new(&extra).unwrap().0
}

/// A source that gives a few bytes a read, so a buffer holds no more of
/// the line than its chunking asks for: one read of a short line would
/// put all of it in the first buffer, and nothing would be split.
struct Trickle<'l> {
    line: Cursor<&'l [u8]>,
    /// The most bytes one read gives.
    most: usize,
    /// How many reads it gives before each one fails.
    reads: usize,
}

impl<'l> Trickle<'l> {
    /// The source of `line` for buffers of `chunking`.
    fn new(line: &'l [u8], chunking: Chunking) -> Self {
        Self {
            line: Cursor::new(line),
            most: chunking.chunk.clamp(1, READ),
            reads: usize::MAX,
        }
    }
}

impl Read for Trickle<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.reads == 0 {
            return Err(std::io::Error::other("read"));
        }
        self.reads -= 1;
        let most = buf.len().min(self.most);

        self.line.read(&mut buf[..most])
    }
}

impl Seek for Trickle<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.line.seek(to)
    }
}

/// `line` redacted in buffers of `chunking`, no read longer than a chunk.
fn streamed(r: &Redactor, line: &str, chunking: Chunking) -> (String, Scrubbed) {
    let mut sink = Vec::new();
    let mut source = Trickle::new(line.as_bytes(), chunking);
    let out = r.redact_stream(&mut source, &mut sink, chunking).unwrap();

    (String::from_utf8(sink).unwrap(), out)
}

/// Every chunk and overlap small enough that the strings of `line` are
/// longer than a buffer gives what [`Redactor::redact_line`] gives.
fn same(r: &Redactor, line: &str, overlap: usize) {
    let whole = r.redact_line(line);
    for chunk in [1, 2, 3, 7, 16, 61] {
        let chunking = Chunking { chunk, overlap };
        let (text, out) = streamed(r, line, chunking);
        assert_eq!(text, whole.text, "chunk {chunk}: {line:?}");
        assert_eq!(out.rules, whole.rules, "chunk {chunk}: {line:?}");
        assert_eq!(out.limited, whole.limited, "chunk {chunk}: {line:?}");
    }
}

/// Longer than every secret the tests put in a line.
const OVERLAP: usize = 96;

#[test]
fn a_secret_is_redacted_wherever_a_chunk_splits_it() {
    let r = redactor(&["ACME-[0-9]{8}"]);
    let jwt = "eyJhbGciOiJ9.eyJzdWIiOiIx.c2lnbmF0dXJl";
    for secret in [AWS, "ACME-12345678", jwt] {
        for at in 0..(2 * OVERLAP + 70) {
            let line = format!(
                "{{\"text\":\"{} {secret} {}\"}}",
                "a".repeat(at),
                "b ".repeat(130)
            );
            let whole = r.redact_line(&line);
            assert!(!whole.text.contains(secret), "{line}");
            let chunking = Chunking {
                chunk: 16,
                overlap: OVERLAP,
            };
            assert_eq!(streamed(&r, &line, chunking).0, whole.text, "{at}");
        }
    }
}

#[test]
fn a_long_line_is_redacted_as_redact_line_redacts_it() {
    let r = redactor(&["ACME-[0-9]{8}", "é{3}"]);
    let filler = "word é😀 ".repeat(40);
    let lines = [
        format!("{{\"a\":\"{filler}\",\"b\":1}}"),
        format!("{{\"a\":\"{filler}{AWS}\\n{filler}\\u0041KIAIOSFODNN7EXAMPLE {filler}\"}}"),
        format!("{{\"a\":\"{filler}\\\"{AWS}\\\"{filler}\",\"{AWS}\":\"x\\/y{filler}\"}}"),
        // Word boundaries: no match inside a longer word.
        format!("[\"{filler}x{AWS}\",\"{AWS}y{filler}\",\"{filler}_{AWS}_{filler}\"]"),
        // A match the cut uncovers, and two side by side.
        format!("\"{filler} ACME-12345678{AWS} {filler}{AWS}ACME-12345678{filler}\""),
        format!("\"{filler}éééé{filler}\""),
        // No JSON string: redacted as it stands.
        format!("{{\"a\":\"{filler}\\q {AWS} {filler}\"}}"),
        format!("{{\"a\":\"{filler}\t{AWS}\"}}"),
        format!("{{\"a\":\"{filler} {AWS}"),
        format!("{{\"a\":\"{filler}\\"),
        // Long text between strings.
        format!("[{}{AWS} {},\"x\"]", "1, ".repeat(200), "2, ".repeat(200)),
        String::new(),
    ];
    for line in &lines {
        same(&r, line, OVERLAP);
    }
}

#[test]
fn a_string_no_rule_matches_stays_byte_for_byte() {
    let r = redactor(&[]);
    let line = format!("\"{}\\u0041\\/\"", "plain ".repeat(100));
    let chunking = Chunking {
        chunk: 5,
        overlap: 8,
    };

    assert_eq!(
        streamed(&r, &line, chunking),
        (line.clone(), Scrubbed::default())
    );
}

#[test]
fn a_private_key_longer_than_the_overlap_is_one_marker() {
    let r = redactor(&[]);
    let body = "A1b2 ".repeat(200);
    let line = format!(
        "\"before -----BEGIN RSA PRIVATE KEY-----{body}-----END RSA PRIVATE KEY----- {}\"",
        "after ".repeat(60)
    );

    let (text, out) = streamed(
        &r,
        &line,
        Chunking {
            chunk: 16,
            overlap: 40,
        },
    );

    assert_eq!(text, r.redact_line(&line).text);
    assert_eq!(out.rules, ["private_key"]);
}

/// Buffers far smaller than what the tests below put between the ends of
/// a match.
const SMALL: Chunking = Chunking {
    chunk: 16,
    overlap: OVERLAP,
};

#[test]
fn a_private_key_longer_than_any_buffer_is_one_marker_and_the_rest_stays() {
    let r = redactor(&[]);
    let body = "k".repeat(LONG);
    let key = format!("-----BEGIN PRIVATE KEY----- {body}-----END PRIVATE KEY-----");
    for (literal, before) in [("", "x "), ("\\q", "x "), ("", "")] {
        let line = format!("{{\"a\":\"ok\",\"b\":\"{literal}{before}{key} rest\",\"c\":\"z\"}}");

        let (text, out) = streamed(&r, &line, SMALL);

        assert!(text.contains("[REDACTED:private_key] rest"), "{text}");
        assert_eq!(text, r.redact_line(&line).text);
        assert_eq!(out.rules, ["private_key"]);
        assert!(!out.limited);
    }
}

#[test]
fn a_match_whose_ends_no_buffer_holds_together_is_one_marker() {
    let far = "abc def ".repeat(100);
    let jwt = format!("eyJhbGciOiJ9.eyJ{}.SECRETSIGNATURE", "A".repeat(900));
    let lazy = r"BEGIN[\s\S]*?END";
    for (pattern, text, after) in [
        (lazy, format!("BEGIN {far} SECRET {far} END"), " z"),
        // An END in sight, and the last one far past it.
        (
            r"BEGIN[\s\S]*END",
            format!("BEGIN x END {far} SECRET {far} END"),
            " z",
        ),
        // A second BEGIN whose END is in sight.
        (lazy, format!("BEGIN SECRET {far} BEGIN x END"), " z"),
        ("ACME", jwt, " z"),
        // A match that ends with the string.
        (r"(?s)BEGIN.+", format!("BEGIN {far} SECRET {far}"), ""),
    ] {
        let r = redactor(&[pattern]);
        for before in [0, 1, 20] {
            let line = format!("{{\"a\":\"{}{text}{after}\"}}", far.repeat(before));
            assert!(!r.redact_line(&line).text.contains("SECRET"));

            for chunk in [1, 16, 500] {
                let chunking = Chunking {
                    chunk,
                    overlap: OVERLAP,
                };
                let (got, out) = streamed(&r, &line, chunking);

                assert_eq!(got, r.redact_line(&line).text, "{pattern} {chunk}");
                assert_eq!(out.rules.len(), 1);
            }
        }
    }
}

#[test]
fn a_rule_that_cannot_be_walked_leaves_only_the_scan_limit_marker() {
    let mut r = redactor(&[]);
    r.rules.push(crate::rule::tests::unwalkable());

    let (text, out) = streamed(&r, &format!("[\"{}\"]", "word ".repeat(100)), SMALL);

    assert_eq!(text, format!("[\"{SCAN_LIMIT_MARKER}\"]"));
    assert!(out.limited);
}

/// A pattern that looks for its far end from every `q`, and matches the
/// `q` alone when it finds none: each search reads all that is left.
const FAR_END: &str = r"q(?:[\s\S]*zzz)?";

#[test]
fn a_string_whose_searches_reach_the_scan_limit_is_the_marker() {
    let r = redactor(&[FAR_END]);
    let body = "q".repeat(3000);
    for literal in [format!("\"{body}\""), format!("\"\\q{body}\"")] {
        let line = format!("[{literal},\"after\"]");

        let (text, out) = streamed(&r, &line, SMALL);

        assert_eq!(text, format!("[\"{SCAN_LIMIT_MARKER}\",\"after\"]"));
        assert!(out.limited && out.rules.is_empty());
    }
    let (text, _) = streamed(&r, &format!("1 {body} 2"), SMALL);
    assert_eq!(text, SCAN_LIMIT_MARKER, "text between strings");
}

#[test]
fn a_string_of_more_matches_than_are_held_is_the_scan_limit_s_marker() {
    let rule = crate::RedactionRule::new("a", "a").unwrap();
    let r = Redactor { rules: vec![rule] };
    let chunking = Chunking {
        chunk: READ,
        overlap: 1,
    };

    assert_eq!(MOST_MATCHES, 262_144, "what SEC-05 says");
    let line = format!("[\"{}\"]", "a ".repeat(MOST_MATCHES + 1));
    let (text, out) = streamed(&r, &line, chunking);
    assert_eq!(text, format!("[\"{SCAN_LIMIT_MARKER}\"]"));
    assert!(out.limited && out.rules.is_empty());

    let (text, out) = streamed(&r, &line.replacen('a', " ", 1), chunking);
    assert!(text.starts_with("[\"  [REDACTED:a] [REDACTED:a] "));
    assert!(!out.limited && out.rules.len() == MOST_MATCHES);
}

#[test]
fn a_stretch_past_the_scan_limit_leaves_only_its_marker() {
    // Each match uncovers the next only as the end of its stretch.
    let r = redactor(&[r"q\b"]);
    let line = format!("\"{}{} {AWS}\"", "q".repeat(400), " tail".repeat(40));
    let chunking = Chunking {
        chunk: 4000,
        overlap: 8,
    };
    let small = Chunking {
        chunk: 16,
        overlap: 8,
    };

    assert!(r.redact_line(&line).limited);
    for chunking in [chunking, small] {
        let (text, out) = streamed(&r, &line, chunking);
        assert_eq!(text, format!("\"{SCAN_LIMIT_MARKER}\""));
        assert!(out.limited && out.rules.is_empty());
    }
}

/// Longer than a read, so a piece's later bytes reach it apart.
const LONG: usize = 200_000;

#[test]
fn a_line_of_many_reads_is_redacted_as_redact_line_redacts_it() {
    let r = redactor(&[]);
    let filler = "é ".repeat(LONG / 3);
    let chunking = Chunking {
        chunk: 1000,
        overlap: OVERLAP,
    };
    for line in [
        // A read ends inside a character.
        format!("{{\"a\":\"x{filler}{AWS} {filler}\"}}"),
        format!("{{\"a\":\"xx{filler}{AWS}\"}}"),
        // No JSON string, found before the last read.
        format!("\"\\q{filler}{AWS} {filler}\""),
    ] {
        let whole = r.redact_line(&line);
        let (text, out) = streamed(&r, &line, chunking);
        assert!(text == whole.text, "{}", &line[..8]);
        assert_eq!(out.rules, whole.rules);
    }
}

#[test]
fn a_character_the_next_bytes_may_complete_is_left_for_them() {
    let read = |bytes, end| characters(bytes, end).ok();

    assert_eq!(read("aé".as_bytes(), false), Some("aé"));
    assert_eq!(read(b"a\xc3", false), Some("a"));
    assert_eq!(read(b"\xf0\x9f\x98", false), Some(""));
    assert_eq!(read(b"a\xc3", true), None, "the text ends in it");
    assert_eq!(read(b"a\xc3b", false), None, "the next byte does not");
    assert_eq!(read(b"\xff", false), None);
}

#[test]
fn a_production_buffer_keeps_a_megabyte_in_sight_past_a_match() {
    let chunking = Chunking::default();

    assert!(chunking.overlap >= 1 << 20);
    assert!(chunking.chunk >= chunking.overlap);
}

#[test]
fn a_chunking_of_nothing_still_moves_on() {
    let r = redactor(&[]);
    let line = format!("\"{AWS} {}\"", "word ".repeat(30));
    let chunking = Chunking {
        chunk: 0,
        overlap: 0,
    };

    let (text, _) = streamed(&r, &line, chunking);

    assert_eq!(text, r.redact_line(&line).text);
}

#[test]
fn a_chain_of_matches_each_uncovering_another_is_redacted() {
    const TOKEN: &str = "xoxb-1234567890";
    let words = " word word word word word word word word word word word ";
    let key = "-----BEGIN PRIVATE KEY-----";
    let end = "-----END PRIVATE KEY-----";
    let to_the_end = r"x[^_]*\z";
    let sets: [(&[&str], String); 7] = [
        // The key ends where the match after it starts, too far from the
        // marker that ends both to be in sight by then.
        (&[to_the_end], format!("{AWS}{TOKEN}{end}{TOKEN}_{words}")),
        // What follows a match only its stretch holds is still that
        // stretch's, and so is the name of its marker.
        (&[to_the_end], format!("{words}{AWS}{TOKEN}{key}_")),
        (
            &["ACME-[0-9]{8}", to_the_end],
            format!("{words}{AWS}{TOKEN}{words}{words}ACME-12345678_"),
        ),
        // One match starts at a cut, and one that ends at the next
        // overlaps it.
        (
            &["ACME-[0-9]{8}", r"\bBEGIN[\s\S]*END", to_the_end],
            format!(
                "ACME-12345678BEGIN{words}AKIA{TOKEN}{end}{TOKEN}{words}_{}",
                words.repeat(8)
            ),
        ),
        // What starts at one cut is cut itself, and still overlapped by
        // what ends at the next.
        (
            &["ACME-[0-9]{8}", to_the_end],
            format!(
                "ACME-12345678{end}xé{words}ACME-12345678{TOKEN}é{words}{TOKEN}_{TOKEN}{TOKEN}"
            ),
        ),
        (
            &["ACME-[0-9]{8}", r"\bBEGIN[\s\S]*END", to_the_end],
            format!("AKIAACME-12345678BEGIN{TOKEN}{end}{TOKEN}_{words}"),
        ),
        // A long match ends where a match in sight starts.
        (
            &[r"q{9,}[^_]*\bz\b"],
            format!("{words}qqqqqqqqq{words}{words}z{AWS} _{words}{words}{words}"),
        ),
    ];
    for (patterns, text) in sets {
        let r = redactor(patterns);
        same(&r, &format!("\"{text}\""), 48);
        // Left open, it is redacted as it stands.
        same(&r, &format!("\"{text}"), 48);
    }
}

#[test]
fn a_long_match_the_second_of_two_cuts_uncovers_is_redacted() {
    let words = " word".repeat(12);
    let token = "xoxb-1234567890";
    let line = format!(
        "\"xAKIA{words}é{token}-----END PRIVATE KEY-----_{token}-----BEGIN PRIVATE KEY-----{words} \""
    );
    let r = redactor(&[r"x[^_]*\b_?\z"]);

    let whole = r.redact_line(&line);
    assert_eq!(whole.rules.len(), 3, "{}", whole.text);
    assert!(!whole.text.contains("word") && !whole.text.contains("KEY"));
    same(&r, &line, 48);
}

#[test]
fn matches_that_only_cuts_uncover_are_redacted_as_in_a_text_held_whole() {
    let a = |n: usize| "a".repeat(n);
    let words = " word".repeat(9);
    let sets: [(&[&str], String); 6] = [
        // The first match uncovers the second to its end, which the third
        // does: read a buffer at a time, all of it once stayed.
        (
            &[r"\B\w[^x]+word$", r"\W\w*AKIA$", "ACME-[0-9]{8}"],
            format!("w A{}AKIAx-4-8-1-5-1-6-2-3-4-2-wwordACME-12345678", a(65)),
        ),
        // A character of a match stayed.
        (
            &[r"\B_[^_]*\z", "(?m:^)x[^_]*?word", "ACME-[0-9]{8}"],
            format!("sigq_w q{}w {words} word word KEY__{}eyJ", a(33), a(6)),
        ),
        (
            &[
                r"\b{start-half}\W[\s\S]{40,}?[0-9]\b{end}",
                r"(?-u:\b)(?:(?:[a-z ]|^)\B$){1,3}",
                "ACME-[0-9]{8}",
            ],
            format!("{} q_ACME-12345678sk-ant-{} xoxb-3456780041", a(62), a(90)),
        ),
        // Two matches side by side were one.
        (
            &[r"\A[\s\S]{50,70}\b", r"\b[\s\S]{50,70}\z", "ACME"],
            format!(
                "{}w AIOSFODNN7EXAMPLEAIz{} word wordord{words} éw ENDw IOSFODNN7EXxq_w {}ACME-1t-xACMEk-ant-",
                a(49),
                a(37),
                a(62)
            ),
        ),
        (
            &[r"\B\W[\s\S]*?\W(?m:$)", "ACME-[0-9]{8}"],
            format!(
                "ACME-12345678{AWS}-d word word word -----END PRIVATE KEY-----wordAKIAw w AIza{}1234567041ACME-123456",
                a(17)
            ),
        ),
        // Text no rule matches was redacted.
        (
            &[r"\ba[^_]*\w(?m:$)", "ACME-[0-9]{8}"],
            format!(
                "ACME-12345678AIza{}ak-ant-w IOSFODNN7EXAMPLE{}rd word word IOSFODNN7EXAMPLEACME-12345678ACME-12345678-----",
                a(35),
                a(12)
            ),
        ),
    ];
    for (patterns, text) in sets {
        let r = redactor(patterns);
        same(&r, &format!("\"{text}\""), 48);
        // Left open, it is redacted as it stands.
        same(&r, &format!("\"{text}"), 48);
        same(&r, &text, 48);
    }
}

mod drawn;
mod failing;
