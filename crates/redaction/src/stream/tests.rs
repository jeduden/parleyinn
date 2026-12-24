use std::error::Error;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};

use super::*;
use crate::tests::Draw;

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
}

impl Read for Trickle<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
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
    let mut sink = Cursor::new(Vec::new());
    let mut source = Trickle {
        line: Cursor::new(line.as_bytes()),
        most: chunking.chunk.clamp(1, READ),
    };
    let out = r.redact_stream(&mut source, &mut sink, chunking).unwrap();

    (String::from_utf8(sink.into_inner()).unwrap(), out)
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
fn a_private_key_longer_than_the_overlap_grows_the_buffer_and_is_one_marker() {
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

/// Lines drawn from a seed: secrets whole and in halves, boundaries,
/// escapes and quotes, side by side.
fn drawn(seed: u64) -> String {
    const PARTS: [&str; 14] = [
        AWS,
        "AKIA",
        "IOSFODNN7EXAMPLE",
        "ACME-12345678",
        "xoxb-1234567890",
        " ",
        " ",
        "x",
        "_",
        "é",
        "\\n",
        "\\\"",
        "\"",
        "{\"k\":",
    ];
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut line = String::from("\"");
    for _ in 0..(seed % 60 + 20) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let part = usize::try_from(state % PARTS.len() as u64).unwrap_or_default();
        line.push_str(PARTS[part]);
    }

    line
}

#[test]
fn drawn_lines_are_redacted_as_redact_line_redacts_them() {
    let r = redactor(&["ACME-[0-9]{8}"]);
    for seed in 0..6000 {
        same(&r, &drawn(seed), 48);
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
fn a_long_line_that_is_not_utf8_is_an_error() {
    let mut line = "x ".repeat(LONG).into_bytes();
    line[1000] = 0xff;
    let chunking = Chunking {
        chunk: 16,
        overlap: OVERLAP,
    };

    let err = redactor(&[])
        .redact_stream(
            &mut Cursor::new(line),
            &mut Cursor::new(Vec::new()),
            chunking,
        )
        .unwrap_err();

    assert!(
        matches!(&err, StreamError::Read(e) if e.kind() == std::io::ErrorKind::InvalidData),
        "{err:?}"
    );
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
fn a_short_line_that_is_not_utf8_is_an_error() {
    let err = redactor(&[])
        .redact_stream(
            &mut Cursor::new(vec![b'"', 0xff, b'"']),
            &mut Cursor::new(Vec::new()),
            Chunking::default(),
        )
        .unwrap_err();

    assert!(
        matches!(&err, StreamError::Read(e) if e.kind() == std::io::ErrorKind::InvalidData),
        "{err:?}"
    );
}

/// A source and sink that fail at the named step.
struct Failing(&'static str);

impl Read for Failing {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        match self.0 {
            "read" => Err(std::io::Error::other("read")),
            _ => Ok(0),
        }
    }
}

impl Seek for Failing {
    fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
        match self.0 {
            "seek" => Err(std::io::Error::other("seek")),
            _ => Ok(0),
        }
    }
}

impl Write for Failing {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("write"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_failed_seek_read_or_write_is_the_redaction_s_error() {
    let r = redactor(&[]);
    for step in ["seek", "read"] {
        let err = r
            .redact_stream(&mut Failing(step), &mut Failing(""), Chunking::default())
            .unwrap_err();
        assert_eq!(err.source().unwrap().to_string(), step);
        assert_eq!(err.to_string(), "read the line to redact");
    }
    let err = r
        .redact_stream(
            &mut Cursor::new(b"text".to_vec()),
            &mut Failing(""),
            Chunking::default(),
        )
        .unwrap_err();
    assert_eq!(err.source().unwrap().to_string(), "write");
    assert_eq!(err.to_string(), "write the redacted line");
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
    let text = format!(
        "xAKIA{words}é{token}-----END PRIVATE KEY-----_{token}-----BEGIN PRIVATE KEY-----{words} "
    );
    let r = redactor(&[r"x[^_]*\b_?\z"]);

    let (text, _) = streamed(
        &r,
        &format!("\"{text}\""),
        Chunking {
            chunk: 16,
            overlap: 48,
        },
    );

    // The token's own rule may name the second marker.
    assert_eq!(text.matches("[REDACTED:").count(), 3, "{text}");
    assert!(!text.contains("word") && !text.contains("KEY"), "{text}");
}

/// How many lines are drawn for each set of patterns.
const DRAWN: usize = 400;

/// What reads differently streamed than whole, of lines drawn from
/// `parts` and redacted under `patterns`.
fn differing(patterns: &[&str], seed: u64, lines: usize) -> Vec<String> {
    const PARTS: [&str; 24] = [
        AWS,
        "AKIA",
        "IOSFODNN7EXAMPLE",
        "ACME-12345678",
        "ACME-12345678",
        "xoxb-1234567890",
        "sk-ant-",
        "eyJhbGciOiJ9.eyJ",
        ".sigsigsig",
        "BEGIN",
        "END",
        "-----BEGIN PRIVATE KEY-----",
        "-----END PRIVATE KEY-----",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        " word word word word word word word word word word word ",
        " ",
        " ",
        "x",
        "_",
        "é",
        "\\n",
        "\\\"",
        "\\u0041",
        "\"",
    ];
    let r = redactor(patterns);
    let mut draw = Draw::new(seed);
    let mut out = Vec::new();
    for _ in 0..lines {
        let mut line = String::from("\"");
        for _ in 0..draw.below(50) + 10 {
            // Few of the parts that end a string or run to a line's end.
            let part = *draw.of(&PARTS);
            let rare = part == "\"" || part.starts_with("---") || part.starts_with("BEGIN");
            line.push_str(if rare && draw.below(4) > 0 {
                "w "
            } else {
                part
            });
        }
        let whole = r.redact_line(&line);
        for chunk in [5, 40] {
            let chunking = Chunking { chunk, overlap: 48 };
            let (text, scrubbed) = streamed(&r, &line, chunking);
            if (&text, &scrubbed.rules, scrubbed.limited)
                != (&whole.text, &whole.rules, whole.limited)
            {
                out.push(format!(
                    "{line}\n  whole {}\n  chunk {chunk} {text}",
                    whole.text
                ));
            }
        }
    }

    out
}

#[test]
fn matches_of_any_length_are_redacted_as_redact_line_redacts_them() {
    let sets: [&[&str]; 5] = [
        &[],
        &[r"BEGIN[\s\S]*?END", "ACME-[0-9]{8}"],
        &[r"BEGIN[\s\S]*END", "ACME-[0-9]{8}"],
        &[r"(?s)AKIA.*?x_", "BEGIN[^é]*END", r"a+[\s\S]*?\n"],
        &["ACME-[0-9]{8}", r"\w+[\s\S]*?_"],
    ];
    for (seed, patterns) in (1..).zip(sets) {
        let differ = differing(patterns, seed, DRAWN);
        assert!(
            differ.is_empty(),
            "{patterns:?}: {} differ, {}",
            differ.len(),
            differ[0]
        );
    }
}

#[test]
fn a_match_a_cut_uncovers_is_redacted_however_long() {
    let sets: [&[&str]; 4] = [
        &["ACME-[0-9]{8}", r"\bBEGIN[\s\S]*?END\b"],
        &["ACME-[0-9]{8}", r"(?m)^x[\s\S]*?_$"],
        &["ACME-[0-9]{8}", r"BEGIN[\s\S]*\bEND$"],
        &["ACME-[0-9]{8}", r"\bBEGIN[\s\S]*END", r"x[^_]*\z"],
    ];
    for (seed, patterns) in (11..).zip(sets) {
        let differ = differing(patterns, seed, DRAWN);
        assert!(
            differ.is_empty(),
            "{patterns:?}: {} differ, {}",
            differ.len(),
            differ[0]
        );
    }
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
