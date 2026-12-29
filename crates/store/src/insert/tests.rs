use record::commitment::{CommitmentKey, commit};
use record::event::{EventKind, Provenance};
use record::header::SeenHead;
use record::id::{Address, Seq, WriterId};
use serde_json::json;
use testkit::TempDir;

use super::*;
use crate::Store;

/// What an event's row holds beside its header and hash.
type Kept = [Option<String>; 6];

const KEPT: &str = "SELECT content, commitment_key, preview, payload,
        CAST(payload_size AS TEXT), transcript_timestamp FROM events";

fn new_event() -> NewEvent {
    NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Web,
        content: json!({"text": "a line"}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: Some("2026-01-01T00:00:00Z".to_owned()),
    }
}

/// The header of `new`, the first event of a writer, which cites the
/// head of another.
fn header(new: &NewEvent) -> EventHeader {
    let first = |n: u8| Address::new(WriterId::derive(&[n; 32]), Seq::new(1).unwrap());

    EventHeader {
        address: first(1),
        kind: new.kind,
        provenance: new.provenance.clone(),
        prev_hash: RecordDigest::ZERO,
        heads: vec![SeenHead::new(first(2), RecordDigest::of(&[b"cited"]))],
        commitment: commit(&new.commitment_key, &new.content).unwrap(),
    }
}

/// A store with the row of the test's event, `body` saying where its
/// content went, or none for one a purge erased; what the row keeps of
/// the event.
fn inserted(dir: &TempDir, body: Option<&Body>) -> (Store, Kept) {
    let store = Store::open(&dir.path().join("store.db")).unwrap();
    let new = new_event();
    let header = header(&new);
    Inserts::prepare(&store.conn)
        .unwrap()
        .event(&header, header.hash(), body.map(|b| (&new, b)))
        .unwrap();
    let kept = store.conn.query_row(KEPT, [], |r| {
        let column = |i| r.get::<_, Option<String>>(i);
        Ok([
            column(0)?,
            column(1)?,
            column(2)?,
            column(3)?,
            column(4)?,
            column(5)?,
        ])
    });

    (store, kept.unwrap())
}

#[test]
fn a_row_keeps_its_content_inline() {
    let dir = TempDir::new().unwrap();
    let new = new_event();
    let text = r#"{"text":"a line"}"#;

    let (store, kept) = inserted(&dir, Some(&Body::Inline(text.to_owned())));

    let key = Some(new.commitment_key.to_hex());
    let time = new.transcript_timestamp.clone();
    assert_eq!(kept, [Some(text.to_owned()), key, None, None, None, time]);
    let stored = store.event(header(&new).address).unwrap().unwrap();
    assert_eq!(stored.link.header, header(&new));
    assert_eq!(stored.link.hash, header(&new).hash());
    assert_eq!(stored.content, Some(new.content));
}

#[test]
fn a_row_keeps_the_reference_of_a_payload_and_not_its_content() {
    let dir = TempDir::new().unwrap();
    let new = new_event();
    let reference = PayloadReference {
        name: "0a".repeat(32),
        size: 9000,
        preview: "a li".to_owned(),
    };

    let (_, kept) = inserted(&dir, Some(&Body::Payload(reference.clone())));

    assert_eq!(
        kept,
        [
            None,
            Some(new.commitment_key.to_hex()),
            Some(reference.preview),
            Some(reference.name),
            Some("9000".to_owned()),
            new.transcript_timestamp,
        ]
    );
}

#[test]
fn a_row_of_an_event_a_purge_erased_keeps_its_header_hash_and_heads_alone() {
    let dir = TempDir::new().unwrap();
    let header = header(&new_event());

    let (store, kept) = inserted(&dir, None);

    assert_eq!(kept, [const { None }; 6]);
    let stored = store.event(header.address).unwrap().unwrap();
    assert_eq!(stored.link.hash, header.hash());
    assert_eq!(stored.link.header, header);
}

#[test]
fn a_second_event_at_one_address_is_refused() {
    let dir = TempDir::new().unwrap();
    let (store, _) = inserted(&dir, None);
    let header = header(&new_event());

    let err = Inserts::prepare(&store.conn)
        .unwrap()
        .event(&header, header.hash(), None)
        .unwrap_err();

    assert_eq!(
        err.to_string(),
        "the store: UNIQUE constraint failed: events.writer, events.seq"
    );
}

#[test]
fn a_size_past_what_sqlite_stores_is_the_largest_it_stores() {
    assert_eq!(sql_size(5), 5);
    assert_eq!(sql_size(u64::MAX), i64::MAX);
}
