//! A line that cannot be read, or not again, and a sink that cannot be
//! written: an error, after nothing but the beginning of the redacted line.

use std::cell::Cell;
use std::error::Error;
use std::io::Write;

use super::*;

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
fn a_long_piece_that_ends_inside_a_character_is_an_error_and_not_written() {
    let words = "word ".repeat(60);
    for text in [format!("{words}{AWS} "), words] {
        for (open, close) in [("\"", "\""), ("\"", ""), ("\"\\q", "\""), ("", "\"x\"")] {
            let mut line = format!("{open}{text}").into_bytes();
            line.push(0xc3);
            line.extend(close.bytes());
            let mut sink = Vec::new();

            let err = redactor(&[])
                .redact_stream(&mut Trickle::new(&line, SMALL), &mut sink, SMALL)
                .unwrap_err();

            assert!(
                matches!(&err, StreamError::Read(e) if e.kind() == std::io::ErrorKind::InvalidData),
                "{err:?}"
            );
            assert_eq!(sink, b"", "{open}");
        }
    }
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

/// A line of long pieces: a string with secrets, one no rule matches, one
/// past the scan limit of [`LIMITED`], and text between two.
fn long_pieces() -> String {
    let words = "word ".repeat(60);
    let limited = "q".repeat(250);

    format!("{{\"a\":\"{words}{AWS} {words}{AWS}\",\"b\":\"{words}\",\"c\":\"{limited}\",{words}}}")
}

/// A pattern that matches each `q` of a run only once the one after it is
/// cut off.
const LIMITED: &str = r"q\b";

#[test]
fn a_source_that_fails_anywhere_in_a_long_line_leaves_its_redacted_beginning() {
    let r = redactor(&[LIMITED]);
    let line = long_pieces();
    let (whole, out) = streamed(&r, &line, SMALL);
    assert_eq!(whole, r.redact_line(&line).text);
    assert!(out.limited && out.rules.len() == 2, "{whole}");

    let mut begun = std::collections::BTreeSet::new();
    for reads in 0.. {
        let mut source = Trickle::new(line.as_bytes(), SMALL);
        source.reads = reads;
        let mut sink = Vec::new();
        let redacted = r.redact_stream(&mut source, &mut sink, SMALL);

        let text = String::from_utf8(sink).unwrap();
        assert!(whole.starts_with(&text), "{reads}: {text}");
        begun.insert(text.len());
        let Err(err) = redacted else {
            assert_eq!(text, whole);
            break;
        };
        assert_eq!(err.source().unwrap().to_string(), "read");
    }
    assert!(begun.len() > 20, "each piece is begun: {begun:?}");
}

/// A sink that takes a few writes before each one fails.
struct Full {
    bytes: Vec<u8>,
    writes: usize,
}

impl Write for Full {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.writes == 0 {
            return Err(std::io::Error::other("write"));
        }
        self.writes -= 1;

        self.bytes.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_sink_that_fails_anywhere_in_a_long_line_holds_its_redacted_beginning() {
    let r = redactor(&[LIMITED]);
    let line = long_pieces();
    let (whole, _) = streamed(&r, &line, SMALL);

    for writes in 0.. {
        let mut sink = Full {
            bytes: Vec::new(),
            writes,
        };
        let mut source = Trickle::new(line.as_bytes(), SMALL);
        let redacted = r.redact_stream(&mut source, &mut sink, SMALL);

        let text = String::from_utf8(sink.bytes).unwrap();
        assert!(whole.starts_with(&text), "{writes}: {text}");
        let Err(err) = redacted else {
            assert_eq!(text, whole);
            assert!(writes > 20, "{writes}");
            break;
        };
        assert_eq!(err.source().unwrap().to_string(), "write");
    }
}

/// A sink that tells once anything is written to it.
struct Telling<'t> {
    written: &'t Cell<bool>,
    bytes: Vec<u8>,
}

impl Write for Telling<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.written.set(true);

        self.bytes.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A source that gives another line once any of the first is written.
struct Changing<'t> {
    written: &'t Cell<bool>,
    first: Cursor<Vec<u8>>,
    then: Cursor<Vec<u8>>,
}

impl Changing<'_> {
    fn line(&mut self) -> &mut Cursor<Vec<u8>> {
        if self.written.get() {
            &mut self.then
        } else {
            &mut self.first
        }
    }
}

impl Read for Changing<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.line().read(buf)
    }
}

impl Seek for Changing<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.line().seek(to)
    }
}

#[test]
fn a_line_that_changes_while_it_is_written_is_an_error_and_not_begun_again() {
    let written = Cell::new(false);
    let line = |fill: &str| Cursor::new(format!("\"{AWS} {}\"", fill.repeat(60)).into_bytes());
    let mut source = Changing {
        written: &written,
        first: line("word "),
        // No JSON string.
        then: line("\\qqq "),
    };
    let mut sink = Telling {
        written: &written,
        bytes: Vec::new(),
    };

    let redacted = redactor(&[]).redact_stream(&mut source, &mut sink, SMALL);

    let text = String::from_utf8(sink.bytes).unwrap();
    let err = redacted.map(|_| text.clone()).unwrap_err();
    assert_eq!(text, "\"[REDACTED:aws_access_key] word word w");
    assert_eq!(err.to_string(), "read the line to redact");
    assert_eq!(
        err.source().unwrap().to_string(),
        "the line is not what it was when it was read before"
    );
}
