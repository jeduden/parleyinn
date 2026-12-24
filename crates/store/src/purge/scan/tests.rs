use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, Seq, WriterId};
use serde_json::{Value, json};
use testkit::TempDir;

use super::Scan;
use crate::{Erase, NewEvent, Store, StoreError};

const MARKER: &str = "zebra_marker7";
const KINDS: [EventKind; 2] = [EventKind::TranscriptLine, EventKind::UnparsedLine];

/// A scan for the test's marker that has read nothing.
fn scan() -> Scan {
    Scan::new(&KINDS, MARKER)
}

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn at(w: u8, seq: u64) -> Address {
    Address::new(writer(w), Seq::new(seq).unwrap())
}

fn event(n: u8, kind: EventKind, text: &str) -> NewEvent {
    NewEvent {
        kind,
        provenance: Provenance::Web,
        content: json!({"text": text}),
        commitment_key: CommitmentKey::from_bytes([n; 32]),
        transcript_timestamp: None,
    }
}

/// A store whose content above 200 bytes goes to the payload store.
fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("store.db"))
        .unwrap()
        .with_payload_threshold(200)
}

/// The addresses of `held`, in the order they were handed over.
fn addresses(held: &[(Address, Value)]) -> Vec<Address> {
    held.iter().map(|(a, _)| *a).collect()
}

/// What `scan` finds from where it stopped, and how many events it could
/// not read.
fn read_on(store: &Store, scan: &mut Scan) -> (Vec<(Address, Value)>, u64) {
    let mut out = Vec::new();
    let unread = store
        .scan(scan, &mut |address, content| {
            out.push((address, content.clone()));
        })
        .unwrap();

    (out, unread)
}

/// What a scan from the start finds.
fn found(store: &Store) -> (Vec<(Address, Value)>, u64) {
    read_on(store, &mut scan())
}

#[test]
fn each_event_of_the_kinds_holding_the_marker_is_handed_over_as_recorded_payloads_too() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let long = format!("{MARKER} {}", "x".repeat(300));
    let quiet = "y".repeat(300);
    store
        .append(
            writer(2),
            &[
                event(1, EventKind::UnparsedLine, &format!("a \\\"{MARKER}\\\"")),
                event(2, EventKind::TranscriptLine, "nothing here"),
            ],
        )
        .unwrap();
    store
        .append(
            writer(1),
            &[
                event(3, EventKind::TranscriptLine, &long),
                event(4, EventKind::TranscriptLine, &quiet),
                event(5, EventKind::Recall, MARKER),
                event(6, EventKind::TranscriptLine, MARKER),
            ],
        )
        .unwrap();

    let (held, unread) = found(&store);

    assert_eq!(addresses(&held), [at(2, 1), at(1, 1), at(1, 4)]);
    let payload = held.iter().find(|(a, _)| *a == at(1, 1)).unwrap();
    assert_eq!(payload.1["text"], long, "read back from the payload store");
    assert_eq!(unread, 0);
}

#[test]
fn an_erased_event_holds_nothing() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store
        .append(writer(1), &[event(1, EventKind::TranscriptLine, MARKER)])
        .unwrap();
    let erase = Erase {
        writer: writer(1),
        first: Seq::FIRST,
        last: Seq::FIRST,
    };
    store.purge(writer(2), &[], &[erase]).unwrap();

    assert_eq!(found(&store), (Vec::new(), 0));
}

#[test]
fn an_event_that_cannot_be_read_is_counted_and_passed_over() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let long = format!("{MARKER} {}", "x".repeat(300));
    store
        .append(
            writer(1),
            &[
                event(1, EventKind::TranscriptLine, &long),
                event(2, EventKind::TranscriptLine, MARKER),
                event(3, EventKind::TranscriptLine, MARKER),
            ],
        )
        .unwrap();
    store
        .append(writer(2), &[event(4, EventKind::TranscriptLine, MARKER)])
        .unwrap();
    store
        .append(writer(3), &[event(5, EventKind::TranscriptLine, MARKER)])
        .unwrap();
    store
        .append(writer(4), &[event(6, EventKind::TranscriptLine, MARKER)])
        .unwrap();
    // A payload that is gone, a content that is no JSON, a writer whose
    // id does not parse, and a content that is not text.
    let payloads = dir.path().join("payloads");
    for entry in std::fs::read_dir(&payloads).unwrap() {
        std::fs::remove_file(entry.unwrap().path()).unwrap();
    }
    let conn = &store.conn;
    conn.execute(
        &format!("UPDATE events SET content = '{MARKER}' WHERE seq = 2"),
        [],
    )
    .unwrap();
    conn.execute(
        "UPDATE events SET writer = 'no writer' WHERE writer = ?1",
        [writer(2).to_string()],
    )
    .unwrap();
    conn.execute(
        "UPDATE events SET content = CAST(x'ff' AS TEXT) || content WHERE writer = ?1",
        [writer(4).to_string()],
    )
    .unwrap();

    let (held, unread) = found(&store);

    assert_eq!(addresses(&held), [at(1, 3), at(3, 1)]);
    assert_eq!(unread, 4);
}

#[test]
fn a_payload_that_is_not_text_is_counted() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let long = format!("{MARKER} {}", "x".repeat(300));
    store
        .append(writer(1), &[event(1, EventKind::TranscriptLine, &long)])
        .unwrap();
    for entry in std::fs::read_dir(dir.path().join("payloads")).unwrap() {
        std::fs::write(entry.unwrap().path(), [0xff, 0xfe]).unwrap();
    }

    assert_eq!(found(&store), (Vec::new(), 1));
}

#[test]
fn the_events_of_a_segment_of_an_unsupported_version_are_counted_not_read() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let line = || event(1, EventKind::TranscriptLine, MARKER);
    store.append(writer(1), &[line(), line()]).unwrap();
    store.append(writer(1), &[line()]).unwrap();
    store.append(writer(2), &[line()]).unwrap();
    store
        .conn
        .execute(
            "UPDATE segments SET format_version = 99 WHERE writer = ?1 AND first_seq = 3",
            [writer(1).to_string()],
        )
        .unwrap();

    let (held, unread) = found(&store);

    assert_eq!(addresses(&held), [at(1, 1), at(1, 2), at(2, 1)]);
    assert_eq!(unread, 1);

    // A segment row that does not parse leaves none of its writer read.
    store
        .conn
        .execute(
            "UPDATE segments SET format_version = -1 WHERE writer = ?1",
            [writer(1).to_string()],
        )
        .unwrap();
    let (held, unread) = found(&store);
    assert_eq!(held.len(), 1);
    assert_eq!(unread, 3);
}

#[test]
fn a_marker_the_encoding_escapes_is_found_as_it_was_written() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    for marker in ["two words", "a quo\"te", "back\\slash", "line\nbreak"] {
        let text = format!("before {marker} after");
        let [address] = store
            .append(writer(1), &[event(1, EventKind::TranscriptLine, &text)])
            .unwrap()[..]
        else {
            panic!("one address");
        };
        let mut scan = Scan::new(&KINDS, marker);

        assert_eq!(addresses(&read_on(&store, &mut scan).0), [address]);
    }
}

#[test]
fn a_scan_reads_on_from_where_it_stopped_and_knows_when_it_was_overtaken() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let line = |n, text| event(n, EventKind::TranscriptLine, text);
    let long = "y".repeat(300);
    store.append(writer(2), &[line(1, MARKER)]).unwrap();
    let mut scan = scan();
    assert!(scan.overtaken(&store.conn).unwrap(), "it has read nothing");
    assert_eq!(addresses(&read_on(&store, &mut scan).0), [at(2, 1)]);
    assert!(!scan.overtaken(&store.conn).unwrap());

    // Neither another kind nor a line without the marker overtakens it.
    let recall = event(2, EventKind::Recall, MARKER);
    store.append(writer(2), &[recall, line(3, "no")]).unwrap();
    assert!(!scan.overtaken(&store.conn).unwrap());

    // A payload is not read to tell, so it does until it is read.
    store.append(writer(1), &[line(4, &long)]).unwrap();
    assert!(scan.overtaken(&store.conn).unwrap());
    assert_eq!(read_on(&store, &mut scan), (Vec::new(), 0));
    assert!(!scan.overtaken(&store.conn).unwrap());

    store.append(writer(1), &[line(5, MARKER)]).unwrap();
    assert!(scan.overtaken(&store.conn).unwrap());
    assert_eq!(addresses(&read_on(&store, &mut scan).0), [at(1, 2)]);
    assert!(!scan.overtaken(&store.conn).unwrap());
}

#[test]
fn a_purge_planned_on_an_overtaken_scan_changes_nothing_until_it_has_read_on() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let line = |n, text| event(n, EventKind::TranscriptLine, text);
    store.append(writer(1), &[line(1, "to purge")]).unwrap();
    let mut scan = scan();
    read_on(&store, &mut scan);
    store.append(writer(3), &[line(2, MARKER)]).unwrap();
    let erase = [Erase {
        writer: writer(1),
        first: Seq::FIRST,
        last: Seq::FIRST,
    }];

    let refused = store.purge_selecting(writer(2), &[], &erase, &[], Some(&scan));

    assert!(matches!(refused, Err(StoreError::Overtaken)));
    assert!(store.log(writer(1)).unwrap()[0].content.is_some());
    assert!(!store.purge_pending().unwrap());

    read_on(&store, &mut scan);
    let done = store
        .purge_selecting(writer(2), &[], &erase, &[], Some(&scan))
        .unwrap();
    assert_eq!(done.events, 1);
}

#[test]
fn a_failing_store_is_returned() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);
    store.conn.execute_batch("DROP TABLE events").unwrap();

    let failed = store.scan(&mut scan(), &mut |_, _| {});

    assert!(matches!(failed, Err(StoreError::Sqlite(_))));
    assert!(matches!(
        scan().overtaken(&store.conn),
        Err(StoreError::Sqlite(_))
    ));
}
