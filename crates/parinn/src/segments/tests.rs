use super::*;
use administration::node::Node;
use key::random::OsEntropy;
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use store::{NewEvent, Seq, WriterId};

fn segment(n: u8, first: u64, last: u64, version: u32) -> Segment {
    Segment {
        writer: WriterId::derive(&[n; 32]),
        first: Seq::new(first).unwrap(),
        last: Seq::new(last).unwrap(),
        format_version: version,
        closed: false,
    }
}

#[test]
fn every_segment_closed_and_none_newer_shows_no_line() {
    let status = SegmentsStatus {
        schema_version: 1,
        open: Vec::new(),
        unsupported: Vec::new(),
    };

    assert!(status.lines().is_empty());
    assert_eq!(status.json(), json!({"open": [], "unsupported": []}));
}

#[test]
fn open_and_unsupported_segments_are_each_named() {
    let (a, b) = (segment(1, 1, 2, 1), segment(2, 4, 5, 2));
    let status = SegmentsStatus {
        schema_version: 1,
        open: vec![a.clone(), segment(3, 7, 7, 1)],
        unsupported: vec![b.clone()],
    };

    assert_eq!(
        status.lines(),
        [
            format!(
                "writer chains ended without a closed segment: {} (seq 1 to 2), {} (seq 7 to 7)",
                a.writer,
                WriterId::derive(&[3; 32])
            ),
            format!("refused: {}", StoreError::UnsupportedSegment(b.clone())),
        ]
    );
    assert_eq!(
        status.json()["unsupported"],
        json!([{"writer": b.writer.to_string(), "first": 4, "last": 5, "format_version": 2}])
    );
    assert_eq!(
        open_json(std::slice::from_ref(&a)),
        json!([{"writer": a.writer.to_string(), "first": 1, "last": 2}])
    );
}

/// A home after its first start with a second writer whose only segment
/// is of format version 99.
fn refused_home() -> (testkit::TempDir, Home, Store, Node, Vec<Segment>) {
    let dir = testkit::TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join("home").as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let writer = WriterId::derive(&[9; 32]);
    let new = NewEvent {
        kind: EventKind::UnparsedLine,
        provenance: Provenance::Unparsed,
        content: json!({"line": 1, "text": "segment-content-marker"}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    store.append(writer, &[new]).unwrap();
    let conn = rusqlite::Connection::open(home.store()).unwrap();
    conn.execute(
        "UPDATE segments SET format_version = 99 WHERE writer = ?1",
        [writer.to_string()],
    )
    .unwrap();
    let refused = store.unsupported_segments().unwrap();
    (dir, home, store, node, refused)
}

#[test]
fn a_refusal_is_recorded_once_and_carries_no_content() {
    let (_dir, _home, mut store, node, refused) = refused_home();
    let held = store.log(node.device_writer()).unwrap().len();
    let mut stderr = Vec::new();

    record_refusals(&mut store, &node, &refused, "verify", &mut stderr);
    record_refusals(&mut store, &node, &refused, "verify", &mut stderr);

    let log = store.log(node.device_writer()).unwrap();
    assert_eq!(log.len(), held + 1);
    let event = log.last().unwrap();
    assert_eq!(event.link.header.kind, EventKind::SegmentRefusal);
    assert_eq!(
        event.content.as_ref().unwrap(),
        &json!({
            "writer": refused[0].writer.to_string(),
            "first": 1,
            "last": 1,
            "digest": store.segment_digest(&refused[0]).unwrap().to_string(),
            "reason": "unsupported format version",
        })
    );
    assert!(stderr.is_empty());
}

#[test]
fn a_refusal_that_cannot_be_recorded_is_named() {
    let (_dir, home, mut store, node, refused) = refused_home();
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute(
            "UPDATE segments SET format_version = 99 WHERE writer = ?1",
            [node.device_writer().to_string()],
        )
        .unwrap();
    let mut stderr = Vec::new();

    record_refusals(&mut store, &node, &refused, "verify", &mut stderr);

    let said = String::from_utf8(stderr).unwrap();
    assert!(said.contains("record the refusal of"), "{said}");
}
