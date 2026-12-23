use key::random::OsEntropy;
use record::id::WriterId;
use testkit::TempDir;

use super::*;
use crate::home::Home;

/// A started home with a second writer whose only segment is of format
/// version 99.
fn refused_home(dir: &TempDir) -> (Home, Store, Node, WriterId) {
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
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
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute(
            "UPDATE segments SET format_version = 99 WHERE writer = ?1",
            [writer.to_string()],
        )
        .unwrap();
    (home, store, node, writer)
}

#[test]
fn a_refusal_is_recorded_once_and_carries_no_content() {
    let dir = TempDir::new().unwrap();
    let (_home, mut store, node, writer) = refused_home(&dir);
    let held = store.log(node.device_writer()).unwrap().len();

    record(&mut store, &node, &mut OsEntropy).unwrap();
    record(&mut store, &node, &mut OsEntropy).unwrap();

    let log = store.log(node.device_writer()).unwrap();
    assert_eq!(log.len(), held + 1);
    let event = log.last().unwrap();
    assert_eq!(event.link.header.kind, EventKind::SegmentRefusal);
    let segment = store.unsupported_segments().unwrap().remove(0);
    assert_eq!(
        event.content.as_ref().unwrap(),
        &json!({
            "writer": writer.to_string(),
            "first": 1,
            "last": 1,
            "digest": store.segment_digest(&segment).unwrap().to_string(),
            "reason": "unsupported format version",
        })
    );
}

#[test]
fn every_node_start_records_a_refusal() {
    let dir = TempDir::new().unwrap();
    let (home, mut store, node, _) = refused_home(&dir);
    let held = store.log(node.device_writer()).unwrap().len();

    Node::open(&home, &mut store, &mut OsEntropy).unwrap();

    let log = store.log(node.device_writer()).unwrap();
    assert_eq!(log.len(), held + 1);
}

#[test]
fn a_refusal_that_cannot_be_recorded_fails() {
    let dir = TempDir::new().unwrap();
    let (home, mut store, node, _) = refused_home(&dir);
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute(
            "UPDATE segments SET format_version = 99 WHERE writer = ?1",
            [node.device_writer().to_string()],
        )
        .unwrap();

    let err = record(&mut store, &node, &mut OsEntropy).unwrap_err();

    assert!(
        matches!(
            err,
            AdminError::Store(store::StoreError::UnsupportedSegment(_))
        ),
        "{err}"
    );
}

#[test]
fn each_writer_s_refusal_is_recorded() {
    let dir = TempDir::new().unwrap();
    let (home, mut store, node, _) = refused_home(&dir);
    let new = NewEvent {
        kind: EventKind::UnparsedLine,
        provenance: Provenance::Unparsed,
        content: json!({"line": 1, "text": "another"}),
        commitment_key: CommitmentKey::from_bytes([2; 32]),
        transcript_timestamp: None,
    };
    let held = store.log(node.device_writer()).unwrap().len();
    record(&mut store, &node, &mut OsEntropy).unwrap();
    let other = WriterId::derive(&[8; 32]);
    store.append(other, &[new]).unwrap();
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute(
            "UPDATE segments SET format_version = 99 WHERE writer = ?1",
            [other.to_string()],
        )
        .unwrap();

    record_in(&home, &mut store, &mut OsEntropy).unwrap();

    let log = store.log(node.device_writer()).unwrap();
    assert_eq!(log.len(), held + 2);
}
