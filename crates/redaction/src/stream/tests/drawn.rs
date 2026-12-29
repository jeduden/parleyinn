//! Lines and patterns drawn from a seed: redacted in small buffers as a line
//! held whole is.

use super::*;
use crate::tests::Draw;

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
    let mut draw = Draw::new(seed);
    let mut line = String::from("\"");
    for _ in 0..(seed % 60 + 20) {
        line.push_str(draw.of(&PARTS));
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

/// Lines drawn under some patterns, compared streamed and whole.
#[derive(Default)]
struct Compared {
    /// How many were compared.
    lines: usize,
    /// Those that read differently, with both.
    differ: Vec<String>,
    /// How many reached the scan limit only when streamed, as a walk that
    /// reads the same text again and again does.
    limited: usize,
}

impl Compared {
    /// Compares a line drawn by `draw`, redacted by `r` in buffers of
    /// `chunking`.
    fn line(&mut self, r: &Redactor, draw: &mut Draw, chunking: Chunking) {
        let line = drawn_line(draw);
        let whole = r.redact_line(&line);
        let (text, out) = streamed(r, &line, chunking);
        self.lines += 1;
        if out.limited && !whole.limited {
            self.limited += 1;
        } else if (&text, &out.rules, out.limited) != (&whole.text, &whole.rules, whole.limited) {
            self.differ.push(format!(
                "{chunking:?} {line}\n  whole {}\n  long  {text}",
                whole.text
            ));
        }
    }

    /// Compares [`DRAWN`] lines redacted under each of `sets`, no search in
    /// which reaches the scan limit.
    fn sets(sets: &[&[&str]]) {
        for (seed, patterns) in (1..).zip(sets) {
            let (r, mut draw) = (redactor(patterns), Draw::new(seed));
            let mut compared = Self::default();
            for _ in 0..DRAWN {
                for chunk in [5, 40] {
                    let chunking = Chunking { chunk, overlap: 48 };
                    compared.line(&r, &mut draw, chunking);
                }
            }

            assert_eq!(compared.differ, [""; 0], "{patterns:?}");
            assert_eq!(compared.limited, 0, "{patterns:?}");
        }
    }
}

/// A line of one string, closed or not, that few buffers hold.
fn drawn_line(draw: &mut Draw) -> String {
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

    line
}

/// How many lines are drawn for each set of patterns.
const DRAWN: usize = 400;

#[test]
fn matches_of_any_length_are_redacted_as_redact_line_redacts_them() {
    Compared::sets(&[
        &[],
        &[r"BEGIN[\s\S]*?END", "ACME-[0-9]{8}"],
        &[r"BEGIN[\s\S]*END", "ACME-[0-9]{8}"],
        &[r"(?s)AKIA.*?x_", "BEGIN[^é]*END", r"a+[\s\S]*?\n"],
        &["ACME-[0-9]{8}", r"\w+[\s\S]*?_"],
    ]);
}

#[test]
fn a_match_a_cut_uncovers_is_redacted_however_long() {
    Compared::sets(&[
        &["ACME-[0-9]{8}", r"\bBEGIN[\s\S]*?END\b"],
        &["ACME-[0-9]{8}", r"(?m)^x[\s\S]*?_$"],
        &["ACME-[0-9]{8}", r"BEGIN[\s\S]*\bEND$"],
        &["ACME-[0-9]{8}", r"\bBEGIN[\s\S]*END", r"x[^_]*\z"],
    ]);
}

/// A pattern whose matches may be as long as the text, and start or end
/// where it looks around.
fn drawn_pattern(draw: &mut Draw) -> String {
    const FIRST: [&str; 7] = ["", "", r"\b", r"\B", r"\A", "(?m:^)", r"\b{start-half}"];
    const LAST: [&str; 7] = ["", "", r"\b", r"\B", r"\z", "(?m:$)", r"\b{end-half}"];
    const ENDS: [&str; 10] = ["", "a", "x", "_", "é", "word", "BEGIN", "END", r"\w", r"\W"];
    const RUNS: [&str; 10] = [
        r"[\s\S]*",
        r"[\s\S]*?",
        "[^_]*",
        "[^x]+",
        "[^é]*?",
        r"[^\n]*",
        r"\w*",
        r"[\s\S]{40,}?",
        r"[\s\S]{10,60}",
        "[^E]*",
    ];
    let of: [&[&str]; 5] = [&FIRST, &ENDS, &RUNS, &ENDS, &LAST];

    of.map(|of| *draw.of(of)).concat()
}

#[test]
fn drawn_patterns_redact_drawn_lines_as_redact_line_does() {
    // Three of these lines went wrong when a long string was written while
    // it was scanned.
    let mut draw = Draw::new(1836);
    let mut compared = Compared::default();
    for _ in 0..50 {
        // Without the rule set, which takes long to build, but for one that
        // cuts most lines.
        let cuts = r"ACME-[0-9]{8}|AKIA[A-Z0-9]{16}|xoxb-[0-9]{10}".to_owned();
        let mut patterns = vec![cuts];
        patterns.extend((0..3).map(|_| drawn_pattern(&mut draw)));
        let rules = (1..).zip(&patterns).map(|(n, pattern)| {
            let name = crate::extra_pattern(n);
            crate::RedactionRule::new(&name, pattern).unwrap()
        });
        let r = Redactor {
            rules: rules.collect(),
        };
        for _ in 0..20 {
            let chunking = Chunking {
                chunk: draw.below(60) + 1,
                overlap: *draw.of(&[8, 16, 48]),
            };
            compared.line(&r, &mut draw, chunking);
        }

        assert_eq!(compared.differ, [""; 0], "{patterns:?}");
    }
    let Compared { lines, limited, .. } = compared;
    assert!(limited * 50 < lines, "{limited} of {lines}");
}
