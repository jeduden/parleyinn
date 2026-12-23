use std::io::Cursor;

use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use serde_json::json;
use testkit::TempDir;

use super::*;
use crate::Position;

fn writer() -> WriterId {
    WriterId::derive(&[1; 32])
}

fn event(text: &str) -> NewEvent {
    NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::File,
        content: json!({"line": 1, "redactions": 2, "text": text}),
        commitment_key: CommitmentKey::from_bytes([9; 32]),
        transcript_timestamp: None,
    }
}

/// A store holding one event of `text`, appended whole or as a long
/// line whose content carries only the first `head` bytes of it.
fn appended(text: &str, head: Option<usize>, threshold: usize) -> (TempDir, Store) {
    let dir = TempDir::new().unwrap();
    let mut store = Store::open(&dir.path().join("store.db"))
        .unwrap()
        .with_payload_threshold(threshold);
    let source = store.start_generation("t", "d").unwrap();
    let place = Place {
        line: 1,
        offset: 0,
        length: text.len() as u64,
        uuid: None,
    };
    let position = Position {
        offset: place.length,
        lines: 1,
        ..Position::start()
    };
    match head {
        None => store
            .append_lines_refusing(
                writer(),
                &[event(text)],
                std::slice::from_ref(&place),
                &[true],
                source.id,
                &position,
                &[],
            )
            .unwrap(),
        Some(head) => store
            .append_long_line(
                writer(),
                &event(&text[..head]),
                &mut Cursor::new(text.as_bytes()),
                &place,
                true,
                source.id,
                &position,
                &[],
            )
            .unwrap(),
    };

    (dir, store)
}

fn address() -> Address {
    Address::new(writer(), record::id::Seq::FIRST)
}

#[test]
fn a_long_line_is_stored_as_the_same_content_held_whole_is() {
    // Escapes, and characters a read splits.
    let text = format!("needle \"\\\n\u{1}{}", "é😀 ".repeat(30_000));
    for threshold in [64, 1 << 30] {
        let (_a, whole) = appended(&text, None, threshold);
        let (_b, long) = appended(&text, Some(2001), threshold);

        let (a, b) = (
            whole.event(address()).unwrap().unwrap(),
            long.event(address()).unwrap().unwrap(),
        );

        assert_eq!(a, b, "{threshold}");
        assert_eq!(
            whole.preview(address()).unwrap(),
            long.preview(address()).unwrap()
        );
        assert_eq!(a.payload.is_some(), threshold == 64);
    }
}

#[test]
fn a_line_read_again_is_its_provenance_and_where_its_content_is() {
    let text = "x".repeat(200);
    for (threshold, in_payload) in [(64, true), (1 << 20, false)] {
        let (_dir, store) = appended(&text, Some(200), threshold);

        let held = store.held_line(address()).unwrap().unwrap();

        assert_eq!(held.provenance, Provenance::File);
        let mut canonical = String::new();
        let found = match held.content {
            HeldContent::Payload { size, mut bytes } => {
                bytes.read_to_string(&mut canonical).unwrap();
                assert_eq!(size, canonical.len() as u64);
                true
            }
            HeldContent::Inline(content) => {
                canonical = content;
                false
            }
            HeldContent::Erased => panic!("erased"),
        };
        assert_eq!(found, in_payload);
        assert!(canonical.ends_with(&format!(r#""text":"{text}"}}"#)));
    }
}

#[test]
fn a_line_read_again_after_a_purge_is_erased_and_one_never_appended_none() {
    let (_dir, store) = appended("x", Some(1), 0);
    store
        .conn
        .execute("UPDATE events SET content = NULL, payload = NULL", [])
        .unwrap();

    let held = store.held_line(address()).unwrap().unwrap();

    assert!(matches!(held.content, HeldContent::Erased));
    let other = Address::new(WriterId::derive(&[2; 32]), record::id::Seq::FIRST);
    assert!(store.held_line(other).unwrap().is_none());
}

#[test]
fn text_that_is_no_utf8_is_refused() {
    let mut pieces = |_: &str| Ok(());
    for bytes in [&b"a\xff"[..], b"a\xc3"] {
        let err = encoded("{", &mut Cursor::new(bytes), &mut pieces).unwrap_err();

        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }
}

#[test]
fn a_line_read_again_with_a_provenance_the_store_does_not_know_is_corrupt() {
    let (_dir, store) = appended("text", None, 1 << 30);
    store
        .conn
        .execute("UPDATE events SET provenance = 'nobody'", [])
        .unwrap();

    let err = store.held_line(address()).err().unwrap();

    assert!(matches!(err, StoreError::Corrupt { .. }), "{err}");
}
