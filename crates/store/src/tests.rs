use super::*;
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use serde_json::json;
use testkit::TempDir;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn new_event(n: u64) -> NewEvent {
    NewEvent {
        kind: EventKind::UnparsedLine,
        provenance: Provenance::Unparsed,
        content: json!({"text": format!("line {n}")}),
        commitment_key: CommitmentKey::from_bytes([n as u8; 32]),
        transcript_timestamp: None,
    }
}

fn new_events(n: u64) -> Vec<NewEvent> {
    (1..=n).map(new_event).collect()
}

fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("store.db")).unwrap()
}

#[test]
fn a_new_store_records_its_version_and_the_header_field_set() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);

    assert_eq!(store.meta("schema_version").unwrap().as_deref(), Some("1"));
    assert_eq!(
        store.meta("header_field_set").unwrap().as_deref(),
        Some(FIELD_SET)
    );
    assert_eq!(
        store.meta("header_encoding").unwrap().as_deref(),
        Some(ENCODING)
    );
    assert_eq!(store.meta("nothing").unwrap(), None);
    assert!(store.writers().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn the_store_file_is_readable_only_by_its_owner() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    drop(open(&dir));

    let mode = std::fs::metadata(dir.path().join("store.db"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[cfg(unix)]
#[test]
fn a_store_file_others_can_read_is_refused_and_left_as_it_is() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    drop(open(&dir));
    let path = dir.path().join("store.db");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

    let err = Store::open(&path).unwrap_err();

    assert!(
        matches!(err, StoreError::Permissions { mode: 0o644 }),
        "{err}"
    );
    assert_eq!(
        err.to_string(),
        "the store file can be read by others (mode 644): fix its permissions to 600 (SEC-02)"
    );
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o644);
}

#[test]
fn a_store_reopens_with_what_it_held() {
    let dir = TempDir::new().unwrap();
    open(&dir).append(writer(1), &new_events(3)).unwrap();

    let store = open(&dir);

    assert_eq!(store.log(writer(1)).unwrap().len(), 3);
}

#[test]
fn a_store_closed_without_a_checkpoint_leaves_its_log_to_the_next_opener() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("store.db");
    let wal = dir.path().join("store.db-wal");
    drop(open(&dir));
    assert!(
        !wal.exists(),
        "a plain close checkpoints and removes the log"
    );

    let mut store = open(&dir).without_checkpoint_on_close().unwrap();
    store.append(writer(1), &new_events(2)).unwrap();
    drop(store);

    assert!(std::fs::metadata(&wal).unwrap().len() > 0);
    let reopened = Store::open(&path).unwrap();
    assert_eq!(reopened.log(writer(1)).unwrap().len(), 2);
}

#[test]
fn the_store_tells_its_schema_version() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);

    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
}

#[test]
fn a_store_of_a_newer_version_is_refused_and_named() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);
    store
        .conn
        .execute(
            "UPDATE meta SET value = '2' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
    drop(store);

    let err = Store::open(&dir.path().join("store.db")).unwrap_err();

    assert!(matches!(err, StoreError::Newer { found: 2 }), "{err}");
    assert_eq!(
        err.to_string(),
        "the store is schema version 2, newer than this parinn's 1"
    );
}

#[test]
fn a_store_of_an_older_version_is_refused_named_and_left_unchanged() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("store.db");
    let store = open(&dir);
    store
        .conn
        .execute_batch(
            "PRAGMA journal_mode = DELETE; UPDATE meta SET value = '0' WHERE key = 'schema_version'",
        )
        .unwrap();
    drop(store);
    let before = std::fs::read(&path).unwrap();

    let writing = Store::open(&path).unwrap_err();
    let reading = Store::open_read_only(&path).unwrap_err();

    for err in [writing, reading] {
        assert!(matches!(err, StoreError::Older { found: 0 }), "{err}");
        assert_eq!(
            err.to_string(),
            "the store is schema version 0, older than this parinn's 1: no store is migrated before 1.0.0, so move the parinn home aside and regenerate it"
        );
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_store_whose_version_does_not_parse_is_refused() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);
    store
        .conn
        .execute(
            "UPDATE meta SET value = 'x' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
    drop(store);

    let err = Store::open(&dir.path().join("store.db")).unwrap_err();

    assert!(
        matches!(err, StoreError::Corrupt { address: None, .. }),
        "{err}"
    );
}

#[test]
fn a_file_that_is_no_database_is_refused() {
    let dir = TempDir::new().unwrap();
    std::fs::write(
        dir.path().join("store.db"),
        "not sqlite at all, but long enough to read a header from it",
    )
    .unwrap();
    owner_only_file(&dir.path().join("store.db"));

    let err = Store::open(&dir.path().join("store.db")).unwrap_err();

    assert!(matches!(err, StoreError::Sqlite(_)), "{err}");
    assert!(std::error::Error::source(&err).is_some());
}

#[test]
fn append_numbers_each_writer_from_1_and_chains_its_events() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);

    let a = store.append(writer(1), &new_events(3)).unwrap();
    let b = store.append(writer(1), &new_events(2)).unwrap();

    let seqs: Vec<u64> = a.iter().chain(&b).map(|x| x.seq.get()).collect();
    assert_eq!(seqs, [1, 2, 3, 4, 5]);
    let log = store.log(writer(1)).unwrap();
    let links: Vec<Link> = log.iter().map(|s| s.link.clone()).collect();
    assert_eq!(record::chain::check_writer(writer(1), &links), Ok(()));
    assert_eq!(log[0].link.header.prev_hash, RecordDigest::ZERO);
    assert_eq!(log[1].link.header.prev_hash, log[0].link.hash);
}

#[test]
fn an_event_keeps_its_content_and_commitment_key_beside_the_header() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let [address] = store.append(writer(1), &[new_event(7)]).unwrap()[..] else {
        panic!("one address")
    };

    let stored = store.event(address).unwrap().unwrap();

    let d = new_event(7);
    assert_eq!(stored.content, Some(d.content.clone()));
    assert_eq!(stored.commitment_key, Some(d.commitment_key.clone()));
    assert_eq!(
        stored.link.header.commitment,
        record::commitment::commit(&d.commitment_key, &d.content).unwrap()
    );
    assert_eq!(stored.link.header.kind, EventKind::UnparsedLine);
    assert_eq!(stored.link.header.provenance, Provenance::Unparsed);
    assert_eq!(
        store
            .event(Address::new(writer(1), Seq::new(2).unwrap()))
            .unwrap(),
        None
    );
}

#[test]
fn the_first_event_of_a_transaction_cites_the_heads_that_advanced_since_its_writer_last_cited() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let (a, b) = (writer(1), writer(2));

    store.append(a, &new_events(2)).unwrap();
    store.append(b, &new_events(2)).unwrap();
    store.append(b, &new_events(1)).unwrap();
    store.append(a, &new_events(2)).unwrap();
    store.append(a, &new_events(1)).unwrap();

    let la = store.log(a).unwrap();
    let lb = store.log(b).unwrap();
    let cites = |s: &Stored| s.link.header.heads.clone();
    assert_eq!(
        cites(&lb[0]),
        [SeenHead::new(la[1].link.header.address, la[1].link.hash)]
    );
    assert!(cites(&lb[1]).is_empty());
    assert!(cites(&lb[2]).is_empty(), "a's head did not advance");
    assert_eq!(
        cites(&la[2]),
        [SeenHead::new(lb[2].link.header.address, lb[2].link.hash)]
    );
    assert!(cites(&la[3]).is_empty());
    assert!(cites(&la[4]).is_empty(), "b's head did not advance");
    let mut all = std::collections::BTreeMap::new();
    all.insert(a, la.iter().map(|s| s.link.clone()).collect());
    all.insert(b, lb.iter().map(|s| s.link.clone()).collect());
    assert_eq!(record::chain::check_heads(&all), Ok(()));
}

#[test]
fn a_new_event_without_a_canonical_encoding_rolls_back_its_transaction_alone() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let mut batch = new_events(250);
    // Event 160 fails: a hundred to a transaction keeps 100, where fifty
    // would keep 150 and two hundred none.
    batch[159].content = json!({"x": 0.5});

    let err = store.append(writer(1), &batch).unwrap_err();

    assert!(matches!(err, StoreError::Encoding(_)), "{err}");
    assert_eq!(store.log(writer(1)).unwrap().len(), 100);
}

#[test]
fn seats_are_kept_by_writer() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let room = RoomId::derive(&[1; 32], &[2; 16]);
    let seat = StoredSeat {
        writer: writer(1),
        seat: SeatId::derive(&room, &[1; 32]),
        room,
        certificate: json!({"any": "value"}),
    };

    assert_eq!(store.seat_count().unwrap(), 0);
    store.add_seat(&seat).unwrap();

    assert_eq!(store.seat_count().unwrap(), 1);
    assert_eq!(store.seat(writer(1)).unwrap(), Some(seat.clone()));
    assert_eq!(store.seat(writer(2)).unwrap(), None);
    assert_eq!(store.seats().unwrap(), std::slice::from_ref(&seat));
    assert!(matches!(store.add_seat(&seat), Err(StoreError::Sqlite(_))));
}

#[test]
fn a_reader_that_keeps_its_place_reads_only_what_follows_it() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(1), &new_events(3)).unwrap();
    let page = |after, kept| {
        let mut seqs = Vec::new();
        let mut take = |e: Stored| seqs.push(e.link.header.address.seq.get());
        let last = store.visit_page(writer(1), after, 2, &|_, _| kept, &mut take);
        (seqs, last.unwrap().map(Seq::get))
    };

    assert_eq!(page(0, true), (vec![1, 2], Some(2)));
    assert_eq!(page(2, true), (vec![3], Some(3)));
    assert_eq!(page(3, true), (vec![], None));
    assert_eq!(page(u64::MAX, true), (vec![], None));
    assert_eq!(page(0, false), (vec![], Some(2)), "passed, not read");
}

#[test]
fn writers_lists_every_writer_with_an_event_or_a_seat() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(2), &new_events(1)).unwrap();
    store.append(writer(1), &new_events(1)).unwrap();

    let mut want = vec![writer(1), writer(2)];
    want.sort();
    assert_eq!(store.writers().unwrap(), want);
}

/// Sets one column of one stored event to `value`.
fn set(store: &Store, column: &str, value: &str) {
    store
        .conn
        .execute(
            &format!("UPDATE events SET {column} = ?1 WHERE seq = 2"),
            [value],
        )
        .unwrap();
}

#[test]
fn a_stored_row_that_does_not_parse_is_corrupt_and_names_its_event() {
    for (column, value) in [
        ("kind", "message"),
        ("provenance", "system"),
        ("prev_hash", "x"),
        ("commitment", "x"),
        ("hash", "x"),
        ("content", "{"),
        ("commitment_key", "x"),
    ] {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir);
        store.append(writer(1), &new_events(3)).unwrap();
        set(&store, column, value);

        let err = store.log(writer(1)).unwrap_err();

        let at = Address::new(writer(1), Seq::new(2).unwrap());
        match &err {
            StoreError::Corrupt {
                address: Some(a),
                what,
            } if !column.ends_with("hash") => {
                assert_eq!(*a, at, "{column}");
                assert!(what.contains(column), "{column}: {what}");
                assert!(
                    err.to_string()
                        .starts_with(&format!("the stored event {at} is corrupt: ")),
                    "{err}"
                );
            }
            // A chain digest names its hash (REC-31).
            StoreError::Digest {
                address: Some(a), ..
            } if column.ends_with("hash") => {
                assert_eq!(*a, at, "{column}");
                assert_eq!(
                    err.to_string(),
                    format!(
                        "the stored event {at} holds a digest of the record that names no hash"
                    )
                );
            }
            other => panic!("{column}: {other}"),
        }
        assert!(store.event(at).is_err(), "{column}");
    }
}

#[test]
fn a_cited_head_that_does_not_parse_is_corrupt_naming_its_column() {
    for (column, value, what) in [
        ("other_hash", "'x'", "cited head hash"),
        ("other_writer", "'x'", "cited head writer"),
        ("other_seq", "0", "cited head seq"),
    ] {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir);
        store.append(writer(1), &new_events(1)).unwrap();
        store.append(writer(2), &new_events(1)).unwrap();
        store
            .conn
            .execute(&format!("UPDATE event_heads SET {column} = {value}"), [])
            .unwrap();

        let err = store.log(writer(2)).unwrap_err();

        let at = Address::new(writer(2), Seq::FIRST);
        let refused = match &err {
            StoreError::Digest {
                address: Some(a), ..
            } => *a == at && column == "other_hash",
            StoreError::Corrupt {
                address: Some(a),
                what: w,
            } => *a == at && w == what && column != "other_hash",
            _ => false,
        };
        assert!(refused, "{column}: {err}");
    }
}

#[test]
fn a_seat_row_or_writer_id_that_does_not_parse_is_corrupt() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let room = RoomId::derive(&[1; 32], &[2; 16]);
    store
        .add_seat(&StoredSeat {
            writer: writer(1),
            seat: SeatId::derive(&room, &[1; 32]),
            room,
            certificate: json!({}),
        })
        .unwrap();
    for (column, value) in [
        ("certificate", "{"),
        ("room", "x"),
        ("seat", "x"),
        ("writer", "x"),
    ] {
        store
            .conn
            .execute(&format!("UPDATE seats SET {column} = ?1"), [value])
            .unwrap();
        let err = store.seats().unwrap_err();
        assert!(
            matches!(&err, StoreError::Corrupt { address: None, what } if *what == format!("seat {column}")),
            "{column}: {err}"
        );
    }
    store.append(writer(1), &new_events(1)).unwrap();
    store
        .conn
        .execute("UPDATE events SET writer = 'x'", [])
        .unwrap();
    assert!(matches!(store.writers(), Err(StoreError::Corrupt { .. })));
}

#[test]
fn a_purged_event_keeps_its_header_without_content() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(1), &new_events(1)).unwrap();
    store
        .conn
        .execute(
            "UPDATE events SET content = NULL, commitment_key = NULL",
            [],
        )
        .unwrap();

    let stored = store.log(writer(1)).unwrap().remove(0);

    assert_eq!((stored.content, stored.commitment_key), (None, None));
}

#[test]
fn errors_explain_themselves() {
    let corrupt = StoreError::Corrupt {
        address: None,
        what: "x".into(),
    };
    assert_eq!(corrupt.to_string(), "the store is corrupt: x");
    let enc = record::canonical::Error::Number("0.5".into());
    assert_eq!(
        StoreError::Encoding(enc.clone()).to_string(),
        enc.to_string()
    );
    assert!(std::error::Error::source(&StoreError::Encoding(enc)).is_some());
    assert!(std::error::Error::source(&corrupt).is_none());
    let full = StoreError::Full(writer(1));
    assert_eq!(
        full.to_string(),
        format!("writer {} has no seq left", writer(1))
    );
    let io = StoreError::Io(std::io::Error::other("x"));
    assert_eq!(io.to_string(), "the store file: x");
    assert!(std::error::Error::source(&io).is_some());
    let digest = StoreError::Digest {
        address: None,
        error: Box::new(record::digest::RecordDigestError::UnknownHash),
    };
    assert_eq!(
        digest.to_string(),
        "the store holds a digest of an unknown hash"
    );
    assert!(std::error::Error::source(&digest).is_some());
}

#[test]
fn a_stored_seq_outside_the_seqs_is_corrupt() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(1), &new_events(1)).unwrap();
    store
        .conn
        .execute("UPDATE events SET seq = -1", [])
        .unwrap();

    let err = store.log(writer(1)).unwrap_err();

    assert!(
        matches!(&err, StoreError::Corrupt { address: None, what } if what.contains("seq -1")),
        "{err}"
    );
}

#[test]
fn an_append_after_a_corrupt_newest_hash_is_refused() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(1), &new_events(2)).unwrap();
    store
        .conn
        .execute("UPDATE events SET hash = 'x' WHERE seq = 2", [])
        .unwrap();

    let err = store.append(writer(1), &new_events(1)).unwrap_err();

    let at = Address::new(writer(1), Seq::new(2).unwrap());
    assert!(
        matches!(err, StoreError::Digest { address: Some(a), .. } if a == at),
        "{err}"
    );
}

#[test]
fn an_append_that_would_cite_a_corrupt_head_is_refused() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(1), &new_events(1)).unwrap();
    store
        .conn
        .execute("UPDATE events SET hash = 'x'", [])
        .unwrap();

    let err = store.append(writer(2), &new_events(1)).unwrap_err();

    let at = Address::new(writer(1), Seq::FIRST);
    assert!(
        matches!(err, StoreError::Digest { address: Some(a), .. } if a == at),
        "{err}"
    );
}

#[test]
fn an_append_that_would_cite_a_head_with_no_address_is_refused() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(1), &new_events(1)).unwrap();
    store
        .conn
        .execute("UPDATE events SET writer = 'x'", [])
        .unwrap();

    let err = store.append(writer(2), &new_events(1)).unwrap_err();

    assert!(
        matches!(&err, StoreError::Corrupt { address: None, what } if what == "the head it would cite"),
        "{err}"
    );
}

#[test]
fn a_store_shows_its_path_and_a_sqlite_error_its_cause() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);

    assert!(format!("{store:?}").contains("store.db"));
    let err = StoreError::Sqlite(rusqlite::Error::InvalidQuery);
    assert!(err.to_string().starts_with("the store: "), "{err}");
}

fn seat_in(room: RoomId, n: u8) -> StoredSeat {
    StoredSeat {
        writer: writer(n),
        seat: SeatId::derive(&room, &[n; 32]),
        room,
        certificate: json!({"n": n}),
    }
}

#[test]
fn an_event_cites_only_the_heads_of_writers_in_its_own_room() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let (here, there) = (
        RoomId::derive(&[1; 32], &[1; 16]),
        RoomId::derive(&[2; 32], &[2; 16]),
    );
    for seat in [seat_in(here, 1), seat_in(here, 2), seat_in(there, 3)] {
        store.add_seat(&seat).unwrap();
    }
    store.append(writer(1), &new_events(1)).unwrap();
    store.append(writer(3), &new_events(1)).unwrap();

    store.append(writer(2), &new_events(1)).unwrap();

    let cited: Vec<WriterId> = store.log(writer(2)).unwrap()[0]
        .link
        .header
        .heads
        .iter()
        .map(|s| s.address.writer)
        .collect();
    assert_eq!(cited, [writer(1)]);
}

#[test]
fn a_store_whose_header_field_set_or_encoding_differs_is_refused() {
    for key in ["header_field_set", "header_encoding"] {
        let dir = TempDir::new().unwrap();
        let store = open(&dir);
        store
            .conn
            .execute("UPDATE meta SET value = 'other' WHERE key = ?1", [key])
            .unwrap();
        drop(store);

        let err = Store::open(&dir.path().join("store.db")).unwrap_err();

        assert!(
            matches!(&err, StoreError::Format { key: k, found } if k == key && found == "other"),
            "{err}"
        );
        assert_eq!(
            err.to_string(),
            format!(
                "the store records {key} \"other\", which this parinn does not write: no store is migrated before 1.0.0, so move the parinn home aside and regenerate it"
            )
        );
    }
}

#[cfg(unix)]
#[test]
fn a_new_store_file_is_created_readable_only_by_its_owner_before_sqlite_opens_it() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("store.db");

    create_owner_only(&path).unwrap();
    create_owner_only(&path).unwrap();

    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(matches!(
        create_owner_only(&dir.path().join("no/such/dir/store.db")),
        Err(StoreError::Io(_))
    ));
}

#[test]
fn a_snapshot_reads_the_store_as_it_stood_when_it_began() {
    let dir = TempDir::new().unwrap();
    let mut reader = open(&dir);
    let mut writer_side = open(&dir);
    reader.append(writer(1), &new_events(1)).unwrap();

    let seen = reader
        .snapshot(|store| {
            writer_side.append(writer(2), &new_events(1))?;
            store.writers()
        })
        .unwrap();

    assert_eq!(seen, [writer(1)]);
    assert_eq!(reader.writers().unwrap().len(), 2);
}

#[test]
fn a_snapshot_passes_on_its_closure_s_error() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);

    let err = store
        .snapshot(|_| -> Result<(), StoreError> { Err(StoreError::Full(writer(1))) })
        .unwrap_err();

    assert!(matches!(err, StoreError::Full(_)));
    assert!(store.writers().is_ok(), "the snapshot ended");
}

#[test]
fn a_seat_and_the_events_of_two_writers_land_in_one_transaction() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let seat = seat_in(RoomId::derive(&[1; 32], &[1; 16]), 1);
    let mut bad = new_events(1);
    bad[0].content = json!({"x": 0.5});

    let err = store
        .add_seat_and_append_each(&seat, &[(writer(8), &new_events(1)), (writer(9), &bad)])
        .unwrap_err();

    assert!(matches!(err, StoreError::Encoding(_)));
    assert_eq!(store.seats().unwrap(), []);
    assert!(store.log(writer(8)).unwrap().is_empty());

    let addresses = store
        .add_seat_and_append_each(
            &seat,
            &[(writer(8), &new_events(1)), (writer(9), &new_events(2))],
        )
        .unwrap();

    let writers: Vec<WriterId> = addresses.iter().map(|a| a.writer).collect();
    assert_eq!(writers, [writer(8), writer(9), writer(9)]);
    assert_eq!(store.seats().unwrap(), std::slice::from_ref(&seat));
}

#[test]
fn a_snapshot_in_a_transaction_reads_what_it_holds_and_leaves_it_open() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
    store
        .add_seat(&seat_in(RoomId::derive(&[1; 32], &[1; 16]), 1))
        .unwrap();

    let seen = store.snapshot(Store::writers).unwrap();
    let err = store
        .snapshot(|_| -> Result<(), StoreError> { Err(StoreError::Full(writer(1))) })
        .unwrap_err();

    assert_eq!(seen, [writer(1)], "what the transaction wrote is read");
    assert!(matches!(err, StoreError::Full(_)), "{err}");
    assert!(!store.conn.is_autocommit(), "neither snapshot ended it");
    store.conn.execute_batch("ROLLBACK").unwrap();
    assert!(store.writers().unwrap().is_empty());
}

#[test]
fn a_seat_and_its_writer_s_first_events_land_in_one_transaction() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let room = RoomId::derive(&[1; 32], &[1; 16]);
    let seat = seat_in(room, 1);
    let mut bad = new_events(2);
    bad[1].content = json!({"x": 0.5});

    let err = store
        .add_seat_and_append(&seat, writer(9), &bad)
        .unwrap_err();

    assert!(matches!(err, StoreError::Encoding(_)));
    assert_eq!(store.seats().unwrap(), []);
    assert!(store.log(writer(9)).unwrap().is_empty());

    let addresses = store
        .add_seat_and_append(&seat, writer(9), &new_events(2))
        .unwrap();

    assert_eq!(addresses.len(), 2);
    assert_eq!(store.seats().unwrap(), std::slice::from_ref(&seat));
    assert!(matches!(
        store.add_seat_and_append(&seat, writer(9), &new_events(1)),
        Err(StoreError::Sqlite(_))
    ));
    assert_eq!(store.log(writer(9)).unwrap().len(), 2);
}

#[test]
fn a_writer_at_the_last_seq_appends_nothing_more() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(1), &new_events(1)).unwrap();
    store
        .conn
        .execute(
            &format!("UPDATE events SET seq = {}", record::canonical::MAX_SAFE),
            [],
        )
        .unwrap();

    let err = store.append(writer(1), &new_events(1)).unwrap_err();

    assert!(
        matches!(err, StoreError::Full(w) if w == writer(1)),
        "{err}"
    );
}

/// Makes the file at `path` readable by its owner alone, as a store file
/// must be before it is opened (SEC-02).
fn owner_only_file(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// An event whose content is `bytes` of text long.
fn sized_event(n: u8, bytes: usize) -> NewEvent {
    NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::ToolResult("Bash".into()),
        content: json!({"line": n, "text": "x".repeat(bytes)}),
        commitment_key: CommitmentKey::from_bytes([n; 32]),
        transcript_timestamp: None,
    }
}

#[test]
fn content_above_the_threshold_goes_to_the_payload_store_and_reads_back_whole() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let big = sized_event(1, 20 << 10);

    let [address] = store.append(writer(1), std::slice::from_ref(&big)).unwrap()[..] else {
        panic!("one address")
    };

    let stored = store.event(address).unwrap().unwrap();
    assert_eq!(stored.content.as_ref(), Some(&big.content));
    let payload = stored.payload.clone().unwrap();
    let canonical = record::canonical::encode(&big.content).unwrap();
    assert_eq!(payload.name, payload::name(&big.commitment_key));
    assert_eq!(payload.size, canonical.len() as u64);
    assert_eq!(payload.preview, "x".repeat(512));
    assert_eq!(
        stored.link.header.commitment,
        record::commitment::commit(&big.commitment_key, &big.content).unwrap()
    );
    let file = dir.path().join("payloads").join(&payload.name);
    assert_eq!(std::fs::read_to_string(file).unwrap(), canonical);
    let inline: Option<String> = store
        .conn
        .query_row("SELECT content FROM events", [], |r| r.get(0))
        .unwrap();
    assert_eq!(inline, None, "the row keeps no copy of the content");
}

#[test]
fn content_at_or_below_the_threshold_stays_inline() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let small = sized_event(1, 2 << 10);

    store
        .append(writer(1), std::slice::from_ref(&small))
        .unwrap();

    let stored = store.log(writer(1)).unwrap().remove(0);
    assert_eq!(stored.content, Some(small.content));
    assert_eq!(stored.payload, None);
    assert!(!dir.path().join("payloads").exists());
}

#[test]
fn the_payload_threshold_is_set_per_store() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir).with_payload_threshold(100);
    let canonical = record::canonical::encode(&sized_event(1, 90).content).unwrap();
    assert!(canonical.len() > 100);

    store
        .append(writer(1), &[sized_event(1, 90), sized_event(2, 10)])
        .unwrap();

    let log = store.log(writer(1)).unwrap();
    assert!(log[0].payload.is_some());
    assert!(log[1].payload.is_none());
    assert_eq!(DEFAULT_PAYLOAD_THRESHOLD, 8192);
}

#[test]
fn a_payload_goes_through_the_store_s_disk() {
    use std::sync::{Arc, Mutex};
    #[derive(Clone, Default)]
    struct Count(Arc<Mutex<usize>>);
    impl Disk for Count {
        fn write_synced(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
            *self.0.lock().unwrap() += 1;
            OsDisk.write_synced(path, bytes)
        }
        fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
            OsDisk.rename(from, to)
        }
        fn sync_dir(&self, dir: &Path) -> std::io::Result<()> {
            OsDisk.sync_dir(dir)
        }
        fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
            OsDisk.read(path)
        }
        fn remove(&self, path: &Path) -> std::io::Result<()> {
            OsDisk.remove(path)
        }
    }
    let dir = TempDir::new().unwrap();
    let count = Count::default();
    let mut store = open(&dir).with_disk(Box::new(count.clone()));

    store.append(writer(1), &[sized_event(1, 9000)]).unwrap();

    assert_eq!(*count.0.lock().unwrap(), 1);
}

#[cfg(target_os = "linux")]
mod path_not_utf_8;
mod seat_kinds;
mod segments_and_forks;

#[test]
fn a_visit_of_a_log_reads_only_the_events_it_keeps_in_seq_order() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir).with_payload_threshold(100);
    let kept = |n: u64| NewEvent {
        provenance: Provenance::ToolCall,
        ..sized_event(n as u8, 10)
    };
    store
        .append(writer(1), &[kept(1), sized_event(2, 900), kept(3)])
        .unwrap();
    // The skipped event's payload is gone: reading it would fail.
    std::fs::remove_dir_all(dir.path().join("payloads")).unwrap();

    let mut seen = Vec::new();
    store
        .visit_log(
            writer(1),
            &|kind, provenance| {
                kind == EventKind::TranscriptLine && *provenance == Provenance::ToolCall
            },
            &mut |event| seen.push((event.link.header.address.seq.get(), event.content)),
        )
        .unwrap();

    assert_eq!(
        seen,
        [
            (1, Some(json!({"line": 1, "text": "x".repeat(10)}))),
            (3, Some(json!({"line": 3, "text": "x".repeat(10)})))
        ]
    );
    let err = store
        .visit_log(writer(1), &|_, _| true, &mut |_| ())
        .unwrap_err();
    assert!(
        matches!(&err, StoreError::Payload { address, .. }
            if address.writer == writer(1) && address.seq.get() == 2),
        "{err}"
    );
}

#[test]
fn a_visit_of_a_log_reads_a_row_whose_class_does_not_parse_and_names_it_corrupt() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(1), &new_events(2)).unwrap();
    store
        .conn
        .execute(
            "UPDATE events SET provenance = 'nonsense' WHERE seq = 2",
            [],
        )
        .unwrap();
    let mut seen = 0;

    let err = store
        .visit_log(writer(1), &|_, _| false, &mut |_| seen += 1)
        .unwrap_err();

    assert!(matches!(err, StoreError::Corrupt { .. }), "{err}");
    assert_eq!(seen, 0);
}
