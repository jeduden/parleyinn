use record::commitment::CommitmentKey;
use record::digest::Digest;
use record::event::Provenance;
use record::id::{Seq, WriterId};
use serde_json::{Value, json};
use store::NewEvent;
use testkit::TempDir;

use super::*;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

#[test]
fn a_source_continues_while_its_consumed_prefix_stands_its_purged_lines_zeroed() {
    let dir = TempDir::new().unwrap();
    // The source holding `text`, surveyed two bytes at a time.
    let holds = |source: &Source, text: &str| {
        let path = dir.path().join("a.jsonl");
        std::fs::write(&path, text).unwrap();
        continues(
            source,
            &Survey::of(&path, 2, u64::MAX, &|| false).unwrap(),
            &|| false,
        )
        .unwrap()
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

/// The first address of the log of `writer(n)`.
fn first_of(n: u8) -> Address {
    Address::new(writer(n), Seq::FIRST)
}

/// A store in `dir` whose log of `writer(1)` holds a line, then a repeat
/// reference with each of `contents`; and the address of each.
fn repeats(dir: &TempDir, contents: &[Value]) -> (Store, Vec<Address>) {
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let event = |kind, content| NewEvent {
        kind,
        provenance: Provenance::HarnessText,
        content,
        commitment_key: CommitmentKey::from_bytes([7; 32]),
        transcript_timestamp: None,
    };
    let mut events = vec![event(EventKind::TranscriptLine, json!({"text": "a"}))];
    events.extend(
        contents
            .iter()
            .map(|c| event(EventKind::RepeatReference, c.clone())),
    );
    let at = store.append(writer(1), &events).unwrap();

    (store, at)
}

/// What the line a place names as the event of `kind` at `address` is
/// compared with.
fn compared(store: &Store, kind: EventKind, address: Address) -> Result<String, String> {
    let placed = Placed {
        place: store::Place {
            line: 1,
            offset: 0,
            length: 1,
            uuid: None,
        },
        address,
        kind,
    };

    text_of(store, &placed, usize::MAX)
        .map(|t| t.text)
        .map_err(|e| e.to_string())
}

#[test]
fn a_line_is_compared_with_what_its_event_or_the_one_it_repeats_holds() {
    let dir = TempDir::new().unwrap();
    let (mut store, at) = repeats(&dir, &[json!({"repeats": first_of(1).to_string()})]);
    let both = |store: &Store| {
        (
            compared(store, EventKind::TranscriptLine, at[0]).unwrap(),
            compared(store, EventKind::RepeatReference, at[1]).unwrap(),
        )
    };
    assert_eq!(both(&store), ("a".to_owned(), "a".to_owned()));

    // A purge of the line, then of its repeat reference too.
    for last in [1, 2] {
        let erase = store::Erase {
            writer: writer(1),
            first: Seq::FIRST,
            last: Seq::new(last).unwrap(),
        };
        store.purge(writer(3), &[], &[erase]).unwrap();

        assert_eq!(both(&store), (String::new(), String::new()), "{last}");
    }
}

#[test]
fn an_event_the_store_does_not_hold_or_that_names_none_is_an_error_not_an_empty_line() {
    let dir = TempDir::new().unwrap();
    let missing = first_of(2);
    let (store, at) = repeats(
        &dir,
        &[
            json!({"repeats": missing.to_string()}),
            json!({"repeats": "no address"}),
            json!({}),
        ],
    );

    for (kind, address, corrupt) in [
        (EventKind::TranscriptLine, missing, missing),
        (EventKind::RepeatReference, missing, missing),
        (EventKind::RepeatReference, at[1], missing),
        (EventKind::RepeatReference, at[2], at[2]),
        (EventKind::RepeatReference, at[3], at[3]),
    ] {
        let failed = compared(&store, kind, address).unwrap_err();

        let said = format!("the stored event {corrupt} is corrupt: ");
        assert!(failed.starts_with(&said), "{failed}");
    }
}

#[test]
fn a_source_that_cannot_be_read_again_is_an_error_not_a_rewrite() {
    let dir = TempDir::new().unwrap();
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let mut source = store.start_generation("t", "d").unwrap();
    source.position.offset = 10;

    let gone = behind(&source, 5, &dir.path().join("none"), &|| false);

    assert!(matches!(gone, Err(IngestError::Read { .. })), "{gone:?}");
    assert!(!behind(&source, 10, &dir.path().join("none"), &|| false).unwrap());
}
