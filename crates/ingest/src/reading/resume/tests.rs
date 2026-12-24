use record::digest::Digest;
use record::id::{Seq, WriterId};
use testkit::TempDir;

use super::*;

#[test]
fn a_source_continues_while_its_consumed_prefix_stands_its_purged_lines_zeroed() {
    let dir = TempDir::new().unwrap();
    // The source holding `text`, surveyed two bytes at a time.
    let holds = |source: &Source, text: &str| {
        let path = dir.path().join("a.jsonl");
        std::fs::write(&path, text).unwrap();
        continues(source, &Survey::of(&path, 2, u64::MAX).unwrap()).unwrap()
    };
    let mut source = Source {
        id: 1,
        path: "/t/a.jsonl".to_owned(),
        generation: 1,
        directory: "/t".to_owned(),
        position: Position {
            offset: 2,
            prefix: Digest::of(&[b"a\n"]),
            lines: 1,
            seen: 2,
        },
        purged: Vec::new(),
        held_since: None,
        lost: false,
        marked_at: 0,
    };

    assert!(holds(&source, "a\nc"));
    assert!(!holds(&source, "x\nc"));
    assert!(!holds(&source, "a"));
    assert_eq!(as_index(3), 3);

    // A purge zeroed the bytes of the second line: the file still holds
    // them, and they count as zeros.
    source.purged = vec![store::source::Span {
        offset: 1,
        length: 1,
    }];
    source.position.prefix = Digest::of(&[b"a\0"]);
    assert!(holds(&source, "a\nc"));
    assert!(!holds(&source, "x\nc"));
}

#[test]
fn an_event_the_store_does_not_hold_reads_as_an_empty_line() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(&dir.path().join("store.db")).unwrap();
    for kind in [EventKind::TranscriptLine, EventKind::RepeatReference] {
        let placed = Placed {
            place: store::Place {
                line: 1,
                offset: 0,
                length: 1,
                uuid: None,
            },
            address: Address::new(WriterId::derive(&[1; 32]), Seq::FIRST),
            kind,
        };

        let got = text_of(&store, &placed, usize::MAX).unwrap();

        assert_eq!((got.text.as_str(), got.skeletal), ("", false));
    }
}

#[test]
fn a_source_that_cannot_be_read_again_is_an_error_not_a_rewrite() {
    let dir = TempDir::new().unwrap();
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let mut source = store.start_generation("t", "d").unwrap();
    source.position.offset = 10;

    let gone = behind(&source, 5, &dir.path().join("none"));

    assert!(matches!(gone, Err(IngestError::Read { .. })), "{gone:?}");
    assert!(!behind(&source, 10, &dir.path().join("none")).unwrap());
}
