use std::io::Cursor;

use redaction::Redactor;
use redaction::stream::{Chunking, StreamError};

use super::*;

const AWS: &[u8] = b"AKIAIOSFODNN7EXAMPLE";

/// A source that another writer rewrote once it was first read through:
/// whatever is read again holds a secret.
struct Rewritten {
    bytes: Cursor<Vec<u8>>,
    furthest: u64,
}

impl Read for Rewritten {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.bytes.read(buf)?;
        self.furthest = self.furthest.max(self.bytes.position());
        Ok(n)
    }
}

impl Seek for Rewritten {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = self.bytes.seek(to)?;
        if at < self.furthest {
            self.bytes.get_mut()[100..100 + AWS.len()].copy_from_slice(AWS);
        }
        Ok(at)
    }
}

/// A line that is one string no rule matches, of several blocks.
fn clean() -> Vec<u8> {
    format!("\"{}\"", "word ".repeat(50_000)).into_bytes()
}

fn digest(line: &[u8]) -> Digest {
    Digest::of(&[line, b"\n"])
}

fn redacted<R: Read + Seek>(source: &mut R) -> (Result<(), StreamError>, Vec<u8>) {
    let chunking = Chunking {
        chunk: 16,
        overlap: 96,
    };
    let mut sink = Cursor::new(Vec::new());
    let done = Redactor::new(&[])
        .unwrap()
        .0
        .redact_stream(source, &mut sink, chunking)
        .map(drop);

    (done, sink.into_inner())
}

#[test]
fn bytes_no_rule_saw_are_never_copied_from_a_line_read_again() {
    let line = clean();
    let length = line.len() as u64;
    let mut source = Stable::new(
        Rewritten {
            bytes: Cursor::new(line),
            furthest: 0,
        },
        length,
    );

    let (done, written) = redacted(&mut source);

    assert!(done.is_err() && source.changed());
    assert!(!written.windows(AWS.len()).any(|w| w == AWS));
}

#[test]
fn a_line_that_stays_is_read_as_it_is_and_known_by_its_digest() {
    let line = clean();
    let mut source = Stable::new(Cursor::new(line.clone()), line.len() as u64);

    let (done, written) = redacted(&mut source);

    done.unwrap();
    assert_eq!(written, line);
    assert!(!source.changed());
    assert!(source.is(true, digest(&line)));
    assert!(!source.is(false, digest(&line)));
    assert!(!source.is(true, digest(b"other")));
}

#[test]
fn a_line_not_read_whole_is_none_it_was_surveyed_as() {
    let line = clean();
    let mut source = Stable::new(Cursor::new(line.clone()), line.len() as u64);

    source.read_exact(&mut [0; 10]).unwrap();

    assert!(!source.is(true, digest(&line)));
}

#[test]
fn a_line_cut_short_since_it_was_surveyed_is_changed() {
    let mut source = Stable::new(Cursor::new(b"abc".to_vec()), 10);

    let err = source.read(&mut [0; 4]).unwrap_err();

    assert!(source.changed(), "{err}");
}

#[test]
fn a_read_from_anywhere_gives_the_line_s_bytes_there() {
    let line = clean();
    let mut source = Stable::new(Cursor::new(line.clone()), line.len() as u64);
    let mut got = [0; 3];

    // Past blocks not read yet, which are read first, then within one.
    source.seek(SeekFrom::End(-8)).unwrap();
    source.read_exact(&mut got).unwrap();
    assert_eq!(got, line[line.len() - 8..][..3]);
    source.seek(SeekFrom::Current(2)).unwrap();
    source.read_exact(&mut got).unwrap();
    assert_eq!(got, line[line.len() - 3..]);
    assert!(source.is(true, digest(&line)));
}

#[test]
fn a_seek_before_the_line_is_refused_and_moves_nothing() {
    let line = clean();
    let mut source = Stable::new(Cursor::new(line.clone()), line.len() as u64);
    source.seek(SeekFrom::Start(2)).unwrap();

    for before in [SeekFrom::Current(-3), SeekFrom::End(i64::MIN)] {
        let refused = source.seek(before).unwrap_err();

        assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);
    }

    let mut got = [0; 1];
    source.read_exact(&mut got).unwrap();
    assert_eq!(got, line[2..3]);
}
