use std::io::{Cursor, Read, Seek, SeekFrom, Write};

use super::*;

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
        let chunking = Chunking {
            chunk,
            overlap,
            cap: 1 << 20,
        };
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
                cap: 1 << 20,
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
        cap: 64,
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
            cap: 1 << 20,
        },
    );

    assert_eq!(text, r.redact_line(&line).text);
    assert_eq!(out.rules, ["private_key"]);
}

#[test]
fn a_match_past_the_cap_leaves_only_the_scan_limit_marker_of_its_string() {
    let r = redactor(&[]);
    let line = format!(
        "{{\"a\":\"ok\",\"b\":\"x -----BEGIN PRIVATE KEY-----{}\",\"c\":\"z\"}}",
        "secret ".repeat(100)
    );

    let (text, out) = streamed(
        &r,
        &line,
        Chunking {
            chunk: 16,
            overlap: 40,
            cap: 200,
        },
    );

    assert_eq!(
        text,
        "{\"a\":\"ok\",\"b\":\"[REDACTED:redaction_scan_limit]\",\"c\":\"z\"}"
    );
    assert!(out.limited);
}

#[test]
fn a_stretch_past_the_scan_limit_leaves_only_its_marker() {
    // Each match uncovers the next only as the end of its stretch.
    let r = redactor(&[r"q\b"]);
    let line = format!("\"{}{} {AWS}\"", "q".repeat(400), " tail".repeat(40));
    let chunking = Chunking {
        chunk: 4000,
        overlap: 8,
        cap: 1 << 20,
    };
    let small = Chunking {
        chunk: 16,
        overlap: 8,
        cap: 1 << 20,
    };

    assert!(r.redact_line(&line).limited);
    for chunking in [chunking, small] {
        let (text, out) = streamed(&r, &line, chunking);
        assert_eq!(text, format!("\"{SCAN_LIMIT_MARKER}\""));
        assert!(out.limited && out.rules.is_empty());
    }
}

#[test]
fn a_file_takes_back_what_was_written_past_a_mark() {
    let dir = testkit::TempDir::new().unwrap();
    let path = dir.path().join("sink");
    let mut file = std::fs::File::create(&path).unwrap();
    file.write_all(b"kept").unwrap();
    let mark = Sink::mark(&mut file).unwrap();
    file.write_all(b"gone").unwrap();

    file.rewind_to(mark).unwrap();
    file.write_all(b"!").unwrap();

    assert_eq!(std::fs::read(&path).unwrap(), b"kept!");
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
        cap: 1 << 20,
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
fn a_string_past_the_cap_is_the_marker_however_much_follows() {
    let r = redactor(&[]);
    let chunking = Chunking {
        chunk: 16,
        overlap: OVERLAP,
        cap: 1000,
    };
    let body = format!("-----BEGIN PRIVATE KEY----- {}", "k".repeat(LONG));
    for literal in [format!("\"{body}\""), format!("\"\\q{body}\"")] {
        let (text, out) = streamed(&r, &literal, chunking);

        assert_eq!(text, format!("\"{SCAN_LIMIT_MARKER}\""));
        assert!(out.limited);
    }
}

#[test]
fn a_long_line_that_is_not_utf8_is_an_error() {
    let mut line = "x ".repeat(LONG).into_bytes();
    line[1000] = 0xff;
    let chunking = Chunking {
        chunk: 16,
        overlap: OVERLAP,
        cap: 1000,
    };

    let err = redactor(&[])
        .redact_stream(
            &mut Cursor::new(line),
            &mut Cursor::new(Vec::new()),
            chunking,
        )
        .unwrap_err();

    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn a_production_buffer_keeps_a_megabyte_in_sight_past_a_match() {
    let chunking = Chunking::default();

    assert!(chunking.overlap >= 1 << 20);
    assert!(chunking.chunk >= chunking.overlap);
    assert!(chunking.cap > chunking.whole());
}

#[test]
fn a_chunking_of_nothing_still_moves_on() {
    let r = redactor(&[]);
    let line = format!("\"{AWS} {}\"", "word ".repeat(30));
    let chunking = Chunking {
        chunk: 0,
        overlap: 0,
        cap: 0,
    };

    let mut sink = Cursor::new(Vec::new());
    r.redact_stream(&mut Cursor::new(line.as_bytes()), &mut sink, chunking)
        .unwrap();
    let text = String::from_utf8(sink.into_inner()).unwrap();

    assert!(!text.contains(AWS), "{text}");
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

    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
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

impl Sink for Failing {
    fn mark(&mut self) -> std::io::Result<u64> {
        Ok(0)
    }

    fn rewind_to(&mut self, _: u64) -> std::io::Result<()> {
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
        assert_eq!(err.to_string(), step);
    }
    let err = r
        .redact_stream(
            &mut Cursor::new(b"text".to_vec()),
            &mut Failing(""),
            Chunking::default(),
        )
        .unwrap_err();
    assert_eq!(err.to_string(), "write");
}
