use std::cell::Cell;
use std::io::Cursor;
use std::rc::Rc;

use record::id::{Address, Seq, WriterId};
use serde_json::json;

use super::*;

fn address() -> Address {
    Address::new(WriterId::derive(&[1; 32]), Seq::FIRST)
}

fn payload(encoded: &str) -> HeldContent {
    HeldContent::Payload {
        size: encoded.len() as u64,
        bytes: Box::new(Cursor::new(encoded.as_bytes().to_vec())),
    }
}

fn read(content: HeldContent, longest: usize) -> Result<Option<Text>, StoreError> {
    text(address(), content, longest)
}

fn line() -> (String, String) {
    let line = format!("{{\"a\":\"{}\\n\"}}", "é".repeat(5000));
    let encoded = record::canonical::encode(&json!({"line": 1, "text": line})).unwrap();

    (line, encoded)
}

#[test]
fn a_held_line_within_a_window_is_its_text_wherever_it_is_held() {
    let (line, encoded) = line();

    let whole = read(payload(&encoded), 1 << 20).unwrap().unwrap();
    let inline = read(HeldContent::Inline(encoded), 0).unwrap().unwrap();

    assert_eq!(
        (whole.text.as_str(), whole.skeletal),
        (line.as_str(), false)
    );
    assert_eq!(whole, inline);
}

#[test]
fn a_held_line_past_a_window_is_what_it_is_compared_by() {
    let (_, encoded) = line();

    let whole = read(payload(&encoded), 1 << 20).unwrap().unwrap();
    let long = read(payload(&encoded), 100).unwrap().unwrap();

    assert!(long.skeletal);
    assert_eq!(
        whole.comparable().unwrap(),
        long.clone().comparable().unwrap()
    );
}

#[test]
fn a_held_line_past_a_window_reads_whatever_its_content_says_of_it() {
    let (line, encoded) = line();
    let most = record::canonical::MAX_SAFE;
    let redactions = usize::try_from(most).unwrap();
    let content = crate::content(crate::place_of(most, most), &line, redactions);
    let full = record::canonical::encode(&content).unwrap();

    let read = |encoded: &str| read(payload(encoded), 0).unwrap().unwrap();

    assert_eq!(content.as_object().unwrap().len(), 4);
    assert_eq!(read(&full), read(&encoded));
}

#[test]
fn a_held_line_as_long_as_a_window_is_whole_and_one_a_byte_longer_is_not() {
    let (_, encoded) = line();
    let skeletal = |longest| read(payload(&encoded), longest).unwrap().unwrap().skeletal;

    assert!(!skeletal(encoded.len()));
    assert!(skeletal(encoded.len() - 1));
}

/// A payload that counts how often it is read.
struct Counted(Cursor<Vec<u8>>, Rc<Cell<usize>>);

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.1.set(self.1.get() + 1);
        self.0.read(buf)
    }
}

#[test]
fn a_held_line_past_a_window_is_read_a_buffer_at_a_time() {
    let line = format!("{{\"a\":\"{}\"}}", "x".repeat(4 * READ));
    let encoded = record::canonical::encode(&json!({"line": 1, "text": line})).unwrap();
    let reads = Rc::new(Cell::new(0));
    let bytes = Counted(Cursor::new(encoded.clone().into_bytes()), reads.clone());

    let size = encoded.len() as u64;
    let held = read(
        HeldContent::Payload {
            size,
            bytes: Box::new(bytes),
        },
        0,
    );

    assert!(held.unwrap().unwrap().skeletal);
    assert!(reads.get() <= 7, "{} reads of {size} bytes", reads.get());
}

#[test]
fn an_erased_line_is_none() {
    assert_eq!(read(HeldContent::Erased, 0).unwrap(), None);
}

#[test]
fn a_held_content_that_does_not_read_is_refused_whole_or_long() {
    for encoded in [
        r#"{"line":1,"text":"abc"#,
        r#"{"line":1}"#,
        r#"{"line":1,"text":7}"#,
        r#"{"line":1,"text":"\q"}"#,
        r#"{"line":1,"text":"abc"]"#,
        r#"{"line":1,"text":"abc"}x"#,
        r#"{"line" 1,"text":"abc"}"#,
    ] {
        assert!(read(payload(encoded), 0).is_err(), "long: {encoded}");
        assert!(read(payload(encoded), 1 << 20).is_err(), "whole: {encoded}");
    }
    assert!(matches!(
        read(HeldContent::Inline("{".to_owned()), 0),
        Err(StoreError::Corrupt { .. })
    ));
}
