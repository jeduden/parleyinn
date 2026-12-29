use super::*;
use crate::Store;
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use serde_json::json;
use testkit::TempDir;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

/// Two writers of two events each.
fn filled(dir: &TempDir) -> Store {
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let event = || crate::NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::User,
        content: json!({"text": "a"}),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    for n in [1, 2] {
        store.append(writer(n), &[event(), event()]).unwrap();
    }
    store
}

#[test]
fn an_event_is_supported_up_to_its_writer_s_first_unsupported_segment() {
    let set = "UPDATE segments SET format_version = 9 WHERE writer = ?1";
    let split = "UPDATE segments SET first_seq = 2 WHERE writer = ?1";
    let dir = TempDir::new().unwrap();
    let store = filled(&dir);
    for change in [set, split] {
        store.conn.execute(change, [writer(2).to_string()]).unwrap();
    }
    let mut ends = Ends::default();
    let mut supported = |n: u8, seq: i64| {
        let writer = Ok(writer(n).to_string());
        ends.supported(&store.conn, writer, Ok(seq)).unwrap()
    };

    let told = [(1, 1), (1, 2), (2, 1), (2, 2)].map(|(n, seq)| supported(n, seq).is_some());

    assert_eq!(told, [true, true, true, false]);
}

#[test]
fn a_row_that_does_not_convert_or_a_damaged_segment_is_not_supported() {
    let dir = TempDir::new().unwrap();
    let store = filled(&dir);
    let damage = "UPDATE segments SET format_version = -1 WHERE writer = ?1";
    store.conn.execute(damage, [writer(1).to_string()]).unwrap();
    let wrong = || Err(rusqlite::Error::InvalidQuery);
    let rows = [
        (Ok(writer(1).to_string()), Ok(1)),
        (Ok("no writer".to_owned()), Ok(1)),
        (Ok(writer(2).to_string()), Ok(0)),
        (Ok(writer(2).to_string()), wrong()),
    ];

    for (writer, seq) in rows {
        let told = Ends::default().supported(&store.conn, writer, seq).unwrap();

        assert_eq!(told, None);
    }
}
