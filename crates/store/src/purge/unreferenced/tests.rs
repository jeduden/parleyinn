use super::*;
use crate::{Erase, NewEvent};
use record::event::{EventKind, Provenance};
use record::id::{Seq, WriterId};
use serde_json::json;
use std::path::PathBuf;
use testkit::TempDir;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

/// A transcript line keyed by `n`, above the payload threshold when
/// `long`.
fn line(n: u8, long: bool) -> NewEvent {
    let text = "lorem ".repeat(if long { 100 } else { 1 });
    NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Web,
        content: json!({"text": text}),
        commitment_key: CommitmentKey::from_bytes([n; 32]),
        transcript_timestamp: None,
    }
}

/// A store whose content above 200 bytes goes to the payload store,
/// writer 1 holding one inline event and one payload.
fn filled(dir: &TempDir) -> Store {
    let mut store = Store::open(&dir.path().join("store.db"))
        .unwrap()
        .with_payload_threshold(200);
    let events = [line(1, false), line(2, true)];
    store.append(writer(1), &events).unwrap();
    store
}

/// The payload of the event keyed by `n`.
fn payload(n: u8) -> String {
    crate::payload::name(&CommitmentKey::from_bytes([n; 32]))
}

/// Leaves the file `name` in the payload store, as a crash would.
fn left(dir: &TempDir, name: &str) -> PathBuf {
    let path = dir.path().join("payloads").join(name);
    std::fs::write(&path, "a copy of the purged line").unwrap();
    path
}

#[test]
fn a_purge_removes_each_payload_no_event_references_and_nothing_else() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir);
    let whole = left(&dir, &payload(8));
    let temporary = left(&dir, &format!(".tmp-{}", payload(9)));
    let other = left(&dir, "notes.txt");
    let first = Erase {
        writer: writer(1),
        first: Seq::FIRST,
        last: Seq::FIRST,
    };

    let done = store.purge(writer(2), &[], &[first]).unwrap();

    assert_eq!((done.unreferenced, done.finished.payloads), (2, 2));
    assert!(!whole.exists() && !temporary.exists());
    assert!(other.exists(), "no payload, so none of the store's");
    let kept = store.log(writer(1)).unwrap();
    assert!(
        kept[1].content.is_some(),
        "a payload an event references stays"
    );
}

#[test]
fn a_payload_whose_append_commits_before_the_purge_does_stays() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir);
    left(&dir, &payload(3));
    left(&dir, &payload(8));
    let unreferenced = store.unreferenced_payloads().unwrap();
    store.append(writer(1), &[line(3, true)]).unwrap();
    store.conn.execute_batch(super::super::SCHEMA).unwrap();

    let mut unread = Unread::new();
    assert_eq!(unreferenced.journal(&store.conn, &mut unread).unwrap(), 1);
    assert_eq!(unread, Unread::new());

    let journalled = super::super::journalled(&store.conn, PAYLOAD).unwrap();
    let names: Vec<String> = journalled.into_iter().map(|(_, name)| name).collect();
    assert_eq!(names, [payload(8)]);
}

#[test]
fn a_store_that_never_wrote_a_payload_has_none_and_a_directory_it_cannot_list_fails() {
    let dir = TempDir::new().unwrap();
    let store = Store::open(&dir.path().join("store.db")).unwrap();
    assert!(store.unreferenced_payloads().unwrap().names.is_empty());
    std::fs::write(dir.path().join("payloads"), "no directory").unwrap();

    let failed = store.unreferenced_payloads().err().unwrap();

    assert!(matches!(failed, StoreError::Io(_)), "{failed}");
}

/// A payload's name is the one its event's commitment key gives
/// (REC-09). Where the row names another, or that key is damaged, the
/// payload of an event that stays is still its own (I1), and that of a
/// purged one goes: neither fails the purge.
#[test]
fn a_payload_goes_with_its_event_and_only_then_though_its_name_or_key_is_damaged() {
    let damages = [
        "payload = CAST(x'ff' AS TEXT)",
        "payload = 'no payload name'",
        "payload = replace(payload, substr(payload, 1, 8), '01234567')",
        "commitment_key = 'no key'",
        "commitment_key = replace(commitment_key, '02', '03')",
    ];
    for damage in damages {
        for purged in [1, 2] {
            let dir = TempDir::new().unwrap();
            let mut store = filled(&dir);
            let damage = format!("UPDATE events SET {damage} WHERE seq = 2");
            assert_eq!(store.conn.execute(&damage, []).unwrap(), 1);
            let stray = left(&dir, &payload(8));
            let seq = Seq::new(purged).unwrap();
            let range = Erase {
                writer: writer(1),
                first: seq,
                last: seq,
            };

            let done = store.purge(writer(2), &[], &[range]).unwrap();

            assert_eq!(
                (done.unreferenced, done.finish_failure.is_none()),
                (1, true),
                "{damage}"
            );
            assert!(!stray.exists());
            let whole = dir.path().join("payloads").join(payload(2));
            assert_eq!(whole.exists(), purged == 1, "{damage}");
        }
    }
}

/// I1: with its name and its key both damaged, an event no longer tells
/// which payload is its own, so the one no event seems to reference may
/// be. It stays while the event does, and the event counts as unread.
#[test]
fn a_payload_that_may_be_a_damaged_event_s_own_stays_until_that_event_is_purged() {
    for (purged, kept) in [(1, true), (2, false)] {
        let dir = TempDir::new().unwrap();
        let mut store = filled(&dir);
        let damage = "UPDATE events SET payload = 'no name', commitment_key = 'no key'
            WHERE seq = 2";
        assert_eq!(store.conn.execute(damage, []).unwrap(), 1);
        let seq = Seq::new(purged).unwrap();
        let range = Erase {
            writer: writer(1),
            first: seq,
            last: seq,
        };

        let done = store.purge(writer(2), &[], &[range]).unwrap();

        let own = dir.path().join("payloads").join(payload(2));
        assert_eq!(own.exists(), kept, "{purged}");
        assert_eq!(done.unreferenced, u64::from(!kept));
        assert_eq!(done.unread.len(), 1);
    }
}

/// The payload of an event whose name and key agree is told, also when
/// it is gone: it keeps no other from going.
#[test]
fn a_missing_payload_keeps_no_unreferenced_one() {
    let dir = TempDir::new().unwrap();
    let mut store = filled(&dir);
    std::fs::remove_file(dir.path().join("payloads").join(payload(2))).unwrap();
    let stray = left(&dir, &payload(8));

    let done = store.purge(writer(2), &[], &[]).unwrap();

    assert_eq!((done.unreferenced, stray.exists()), (1, false));
}
