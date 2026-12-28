use super::*;
use crate::{NewEvent, Store};
use record::commitment::CommitmentKey;
use record::event::Provenance;
use serde_json::json;
use testkit::TempDir;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("store.db")).unwrap()
}

fn event(kind: EventKind, n: u64) -> NewEvent {
    NewEvent {
        kind,
        provenance: Provenance::HarnessText,
        content: json!({"line": n, "text": format!("line {n}")}),
        commitment_key: CommitmentKey::from_bytes([n as u8; 32]),
        transcript_timestamp: None,
    }
}

fn place(line: u64, uuid: Option<&str>) -> Place {
    Place {
        line,
        offset: (line - 1) * 10,
        length: 10,
        uuid: uuid.map(str::to_owned),
    }
}

fn position(offset: u64, lines: u64) -> Position {
    Position {
        offset,
        prefix: Digest::of(&[b"prefix"]),
        lines,
        seen: offset,
    }
}

#[test]
fn a_new_position_has_read_nothing_and_is_complete() {
    let start = Position::start();

    assert_eq!(start.offset, 0);
    assert_eq!(start.prefix, Digest::of(&[]));
    assert_eq!(start.lines, 0);
    assert!(start.complete());
    assert!(!Position { seen: 5, ..start }.complete());
}

#[test]
fn a_source_starts_at_generation_1_and_each_new_generation_counts_on() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    assert_eq!(store.source("/t/a.jsonl").unwrap(), None);

    let first = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let second = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let other = store.start_generation("/t/b.jsonl", "/t").unwrap();

    assert_eq!(first.generation, 1);
    assert_eq!(first.position, Position::start());
    assert_eq!(first.directory, "/t");
    assert!(!first.lost && first.held_since.is_none());
    assert_eq!(second.generation, 2);
    assert_eq!(other.generation, 1);
    assert_eq!(store.source("/t/a.jsonl").unwrap(), Some(second.clone()));
    assert_eq!(
        store.generations("/t/a.jsonl").unwrap(),
        vec![first.clone(), second.clone()]
    );
    assert_eq!(store.sources().unwrap(), vec![second, other]);
}

#[test]
fn the_superseded_generations_are_those_a_later_one_replaced() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    assert_eq!(store.superseded().unwrap(), Vec::new());

    let first = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let second = store.start_generation("/t/a.jsonl", "/t").unwrap();
    store.start_generation("/t/a.jsonl", "/t").unwrap();
    store.start_generation("/t/b.jsonl", "/t").unwrap();

    assert_eq!(store.superseded().unwrap(), vec![first, second]);
}

#[test]
fn each_ingest_marker_keeps_when_ingest_left_it_there() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir).with_marker_time(1_000);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
    assert_eq!(source.marked_at, 1_000);
    assert_eq!(
        store.source("/t/a.jsonl").unwrap().unwrap().marked_at,
        1_000
    );

    let mut store = store.with_marker_time(2_000);
    store
        .append_lines(
            writer(1),
            &[event(EventKind::TranscriptLine, 1)],
            &[place(1, None)],
            &[true],
            source.id,
            &position(10, 1),
        )
        .unwrap();
    assert_eq!(
        store.source("/t/a.jsonl").unwrap().unwrap().marked_at,
        2_000
    );

    let mut store = store.with_marker_time(3_000);
    store.advance(source.id, &position(10, 1)).unwrap();
    assert_eq!(
        store.source("/t/a.jsonl").unwrap().unwrap().marked_at,
        3_000
    );
    assert_eq!(
        open(&dir).source("/t/a.jsonl").unwrap().unwrap().marked_at,
        3_000
    );
}

#[test]
fn appended_lines_keep_their_places_and_move_the_position_with_them() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let events = [
        event(EventKind::TranscriptLine, 1),
        event(EventKind::TranscriptLine, 2),
    ];
    let places = [place(1, Some("u1")), place(2, None)];

    let out = store
        .append_lines(
            writer(1),
            &events,
            &places,
            &[false, true],
            source.id,
            &position(20, 2),
        )
        .unwrap();

    assert_eq!(out.len(), 2);
    let placed = store.placed(source.id).unwrap();
    assert_eq!(placed.len(), 2);
    assert_eq!(placed[0].place, places[0]);
    assert_eq!(placed[1].address, out[1]);
    assert_eq!(placed[1].kind, EventKind::TranscriptLine);
    assert_eq!(
        store.source("/t/a.jsonl").unwrap().unwrap().position,
        position(20, 2)
    );
    assert!(store.segments(writer(1)).unwrap()[0].closed);
}

#[test]
fn an_append_that_fails_leaves_the_position_where_it_was() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let mut bad = event(EventKind::TranscriptLine, 1);
    bad.content = json!({"x": 0.5});

    let err = store
        .append_lines(
            writer(1),
            &[bad],
            &[place(1, None)],
            &[true],
            source.id,
            &position(10, 1),
        )
        .unwrap_err();

    assert!(matches!(err, crate::StoreError::Encoding(_)), "{err}");
    let now = store.source("/t/a.jsonl").unwrap().unwrap();
    assert_eq!(now.position, Position::start());
    assert!(store.placed(source.id).unwrap().is_empty());
}

#[test]
fn an_append_behind_a_position_another_ingest_moved_is_refused_whole() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
    store
        .append_lines(
            writer(1),
            &[event(EventKind::TranscriptLine, 1)],
            &[place(1, None)],
            &[true],
            source.id,
            &position(10, 1),
        )
        .unwrap();

    // A second ingest read the source before the first appended, and
    // starts again at line 1.
    let err = store
        .append_lines(
            writer(2),
            &[
                event(EventKind::TranscriptLine, 1),
                event(EventKind::TranscriptLine, 2),
            ],
            &[place(1, None), place(2, None)],
            &[false, true],
            source.id,
            &position(20, 2),
        )
        .unwrap_err();

    assert!(
        matches!(err, crate::StoreError::PositionMoved { source: id } if id == source.id),
        "{err}"
    );
    assert!(err.to_string().contains("moved"), "{err}");
    assert!(store.log(writer(2)).unwrap().is_empty());
    assert_eq!(store.placed(source.id).unwrap().len(), 1);
    assert_eq!(
        store.source("/t/a.jsonl").unwrap().unwrap().position,
        position(10, 1)
    );
}

#[test]
fn a_position_moves_only_forward() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();

    store.advance(source.id, &position(20, 2)).unwrap();
    store.advance(source.id, &position(10, 1)).unwrap();

    assert_eq!(
        store.source("/t/a.jsonl").unwrap().unwrap().position,
        position(20, 2),
        "an ingest that read less leaves the position another moved"
    );
}

#[test]
fn refused_copies_of_purged_lines_keep_only_their_zeroed_spans_and_uuids() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let refused = [place(1, Some("u1")), place(2, Some("u2"))];

    store
        .advance_refusing(source.id, &position(20, 2), &refused)
        .unwrap();

    let source = store.source("/t/a.jsonl").unwrap().unwrap();
    assert_eq!(
        source.purged,
        [
            Span {
                offset: 0,
                length: 10
            },
            Span {
                offset: 10,
                length: 10
            }
        ]
    );
    let uuids: Vec<String> = store
        .conn
        .prepare("SELECT uuid FROM transcript_purged_copies ORDER BY line")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(uuids, ["u1", "u2"]);
}

#[test]
fn purged_line_uuids_are_loaded_together_without_event_associations() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let a = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let other = store.start_generation("/other/a.jsonl", "/other").unwrap();

    store
        .advance_refusing(
            a.id,
            &position(20, 2),
            &[place(1, Some("u1")), place(2, Some("u2"))],
        )
        .unwrap();
    store
        .advance_refusing(other.id, &position(10, 1), &[place(1, Some("u3"))])
        .unwrap();

    assert_eq!(
        store.purged_lines("/t").unwrap().uuids,
        BTreeSet::from(["u1".to_owned(), "u2".to_owned()]),
        "the source's own residue counts: a rewritten transcript is a new generation"
    );
    assert_eq!(
        store.purged_lines("/other").unwrap().uuids,
        BTreeSet::from(["u3".to_owned()])
    );
}

#[test]
fn the_lengths_of_purged_lines_that_keep_no_uuid_are_loaded_by_directory() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let a = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let other = store.start_generation("/other/a.jsonl", "/other").unwrap();
    let long = Place {
        line: 3,
        offset: 20,
        length: 44,
        uuid: None,
    };

    store
        .advance_refusing(
            a.id,
            &position(64, 3),
            &[place(1, None), place(2, Some("u2")), long],
        )
        .unwrap();
    store
        .advance_refusing(other.id, &position(10, 1), &[place(1, Some("u3"))])
        .unwrap();

    assert_eq!(
        store.purged_lines("/t").unwrap(),
        PurgedLines {
            uuids: BTreeSet::from(["u2".to_owned()]),
            lengths_without_uuid: BTreeSet::from([10, 44]),
        },
        "the line that keeps its uuid is refused by it, so its length is not held"
    );
    assert_eq!(
        store.purged_lines("/other").unwrap(),
        PurgedLines {
            uuids: BTreeSet::from(["u3".to_owned()]),
            lengths_without_uuid: BTreeSet::new(),
        }
    );
}

#[test]
fn an_advance_that_refuses_no_copy_moves_the_source_and_keeps_no_residue() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();

    store
        .advance_refusing(source.id, &position(10, 1), &[])
        .unwrap();

    assert_eq!(
        store.source("/t/a.jsonl").unwrap().unwrap().position,
        position(10, 1)
    );
    assert!(store.purged_places(source.id).unwrap().is_empty());
}

/// REC-07: the lines a rewritten transcript holds alike with the
/// generation before are behind its position from the start.
#[test]
fn a_generation_starts_at_the_position_it_is_given() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.start_generation("/t/a.jsonl", "/t").unwrap();

    let next = store.start_generation_at("/t/a.jsonl", "/t", position(20, 2));

    let next = next.unwrap();
    assert_eq!((next.generation, &next.position), (2, &position(20, 2)));
    assert_eq!(store.source("/t/a.jsonl").unwrap(), Some(next));
}

/// SEC-31: a purge recomputed the hash of the prefix a position stands
/// at, with the purged bytes zeroed, so an ingest that computed it
/// before never puts its own back.
#[test]
fn a_position_that_stays_where_it_is_keeps_its_hash() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
    store.advance(source.id, &position(10, 1)).unwrap();
    let before = Position {
        prefix: Digest::of(&[b"over the purged bytes"]),
        seen: 30,
        ..position(10, 1)
    };

    store.advance(source.id, &before).unwrap();

    let now = store.source("/t/a.jsonl").unwrap().unwrap();
    assert_eq!(now.position.prefix, position(10, 1).prefix);
    assert_eq!(now.position.seen, 30, "what the source held is kept");
}

/// REC-04, SEC-31: one transaction records the lines, keeps the place
/// of the refused copy between them and moves the position, whose hash
/// the caller computed with the copy's bytes zeroed.
#[test]
fn an_append_that_refuses_a_copy_records_its_lines_and_keeps_only_the_copy_s_place() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let events = [
        event(EventKind::TranscriptLine, 1),
        event(EventKind::TranscriptLine, 3),
        event(EventKind::TranscriptLine, 4),
    ];
    let places = [place(1, Some("u1")), place(3, None), place(4, Some("u4"))];
    let refused = [place(2, Some("u2"))];

    let out = store
        .append_lines_refusing(
            writer(1),
            &events,
            &places,
            &[true, false, true],
            source.id,
            &position(40, 4),
            Along {
                refused: &refused,
                follows: None,
            },
        )
        .unwrap();

    let placed = store.placed(source.id).unwrap();
    let recorded: Vec<(Place, Address)> =
        placed.into_iter().map(|p| (p.place, p.address)).collect();
    let expected: Vec<(Place, Address)> = places.iter().cloned().zip(out.iter().copied()).collect();
    assert_eq!(recorded, expected, "each recorded line keeps its place");
    assert_eq!(
        store.log(writer(1)).unwrap().len(),
        3,
        "no event of the copy"
    );
    assert_eq!(store.purged_places(source.id).unwrap(), refused);
    let now = store.source("/t/a.jsonl").unwrap().unwrap();
    assert_eq!(now.position, position(40, 4));
    let copy = Span {
        offset: 10,
        length: 10,
    };
    assert_eq!(now.purged, [copy], "the span the position's hash zeroes");
    let segments = store.segments(writer(1)).unwrap();
    assert!(segments.len() == 2 && segments.iter().all(|s| s.closed));
}

#[test]
fn an_append_that_refuses_a_copy_behind_a_position_another_ingest_moved_is_refused_whole() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
    store.advance(source.id, &position(10, 1)).unwrap();

    // Another ingest already read line 1, the copy this one would refuse.
    let err = store
        .append_lines_refusing(
            writer(2),
            &[event(EventKind::TranscriptLine, 2)],
            &[place(2, None)],
            &[true],
            source.id,
            &position(20, 2),
            Along {
                refused: &[place(1, Some("u1"))],
                follows: None,
            },
        )
        .unwrap_err();

    assert!(
        matches!(err, StoreError::PositionMoved { source: id } if id == source.id),
        "{err}"
    );
    assert_eq!(
        store.source("/t/a.jsonl").unwrap().unwrap().position,
        position(10, 1)
    );
    assert!(store.purged_places(source.id).unwrap().is_empty());
}

#[test]
fn a_refused_copy_behind_a_position_another_ingest_moved_is_refused_whole() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
    store.advance(source.id, &position(10, 1)).unwrap();

    let err = store
        .advance_refusing(source.id, &position(20, 2), &[place(1, Some("u1"))])
        .unwrap_err();

    assert!(
        matches!(err, StoreError::PositionMoved { source: id } if id == source.id),
        "{err}"
    );
    assert_eq!(
        store.source("/t/a.jsonl").unwrap().unwrap().position,
        position(10, 1)
    );
}

#[test]
fn malformed_purged_copy_tables_fail_without_moving_the_source() {
    for table in [
        "CREATE TABLE transcript_purged_copies (
             source INTEGER PRIMARY KEY
         ) STRICT, WITHOUT ROWID;",
        "CREATE TABLE transcript_purged_copies (
             source INTEGER NOT NULL,
             line INTEGER NOT NULL,
             uuid TEXT NOT NULL,
             PRIMARY KEY (source, line)
         ) STRICT, WITHOUT ROWID;",
    ] {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir);
        let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
        store
            .conn
            .execute_batch(
                "DROP INDEX transcript_purged_copies_uuid;
                 DROP TABLE transcript_purged_copies;",
            )
            .unwrap();
        store.conn.execute_batch(table).unwrap();

        assert!(
            store
                .advance_refusing(source.id, &position(10, 1), &[place(1, Some("u1"))])
                .is_err()
        );
        assert_eq!(offset(&store.conn, source.id).unwrap(), 0);
    }
}

#[test]
fn a_refused_copy_that_cannot_be_inserted_fails_without_moving_the_source() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
    store
        .conn
        .execute_batch(
            "CREATE TRIGGER refuse_copy BEFORE INSERT ON transcript_purged_copies
             BEGIN SELECT RAISE(FAIL, 'refused'); END;",
        )
        .unwrap();

    assert!(
        store
            .advance_refusing(source.id, &position(10, 1), &[place(1, Some("u1"))])
            .is_err()
    );
    assert_eq!(offset(&store.conn, source.id).unwrap(), 0);
}

#[test]
fn a_purged_copy_table_without_spans_makes_a_source_unreadable() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.start_generation("/t/a.jsonl", "/t").unwrap();
    store
        .conn
        .execute_batch(
            "DROP INDEX transcript_purged_copies_uuid;
             DROP TABLE transcript_purged_copies;
             CREATE TABLE transcript_purged_copies (
                 source INTEGER NOT NULL,
                 line INTEGER NOT NULL,
                 uuid TEXT NOT NULL,
                 PRIMARY KEY (source, line)
             ) STRICT, WITHOUT ROWID;",
        )
        .unwrap();

    assert!(store.source("/t/a.jsonl").is_err());
}

#[test]
fn advance_hold_and_lose_change_only_the_state() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();

    store.advance(source.id, &position(7, 1)).unwrap();
    store.hold(source.id, Some(1234)).unwrap();
    let held = store.source("/t/a.jsonl").unwrap().unwrap();
    store.hold(source.id, None).unwrap();
    store.lose(source.id).unwrap();
    let lost = store.source("/t/a.jsonl").unwrap().unwrap();

    assert_eq!(held.position, position(7, 1));
    assert_eq!(held.held_since, Some(1234));
    assert_eq!(lost.held_since, None);
    assert!(lost.lost);
}

#[test]
fn a_line_owner_is_the_first_event_of_another_source_in_the_directory() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let a = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let b = store.start_generation("/t/b.jsonl", "/t").unwrap();
    let elsewhere = store.start_generation("/u/c.jsonl", "/u").unwrap();
    let first = store
        .append_lines(
            writer(1),
            &[event(EventKind::TranscriptLine, 1)],
            &[place(1, Some("u1"))],
            &[true],
            a.id,
            &position(10, 1),
        )
        .unwrap();
    store
        .append_lines(
            writer(2),
            &[event(EventKind::RepeatReference, 1)],
            &[place(1, Some("u2"))],
            &[true],
            b.id,
            &position(10, 1),
        )
        .unwrap();
    store
        .append_lines(
            writer(3),
            &[event(EventKind::TranscriptLine, 1)],
            &[place(1, Some("u3"))],
            &[true],
            elsewhere.id,
            &position(10, 1),
        )
        .unwrap();

    assert_eq!(
        store.line_owner("/t", "u1", "/t/b.jsonl").unwrap(),
        Some(first[0])
    );
    // Its own source, a repeat reference and another directory own none.
    assert_eq!(store.line_owner("/t", "u1", "/t/a.jsonl").unwrap(), None);
    assert_eq!(store.line_owner("/t", "u2", "/t/a.jsonl").unwrap(), None);
    assert_eq!(store.line_owner("/t", "u3", "/t/a.jsonl").unwrap(), None);
}

#[test]
fn the_ingested_run_of_a_writer_is_read_by_the_writer() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let kept = IngestedRun {
        writer: writer(1),
        path: "/t/s.jsonl".into(),
        harness_session: "s".into(),
        agent_id: Some("a1".into()),
    };
    store.add_run(&kept).unwrap();

    assert_eq!(store.ingested_run_of(writer(1)).unwrap(), Some(kept));
    assert_eq!(store.ingested_run_of(writer(2)).unwrap(), None);
}

#[test]
fn the_ingested_run_of_a_source_and_agent_id_is_the_one_kept_last() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let main = IngestedRun {
        writer: writer(1),
        path: "/t/s.jsonl".into(),
        harness_session: "s".into(),
        agent_id: None,
    };
    let sub = IngestedRun {
        writer: writer(2),
        agent_id: Some("a1".into()),
        ..main.clone()
    };

    store.add_run(&main).unwrap();
    store.add_run(&sub).unwrap();
    let twice = store.add_run(&main);
    let later = IngestedRun {
        writer: writer(3),
        ..main.clone()
    };
    store.add_run(&later).unwrap();

    assert!(twice.is_err());
    assert_eq!(
        store.ingested_run("/t/s.jsonl", None).unwrap(),
        Some(later.clone())
    );
    assert_eq!(
        store.ingested_run("/t/s.jsonl", Some("a1")).unwrap(),
        Some(sub.clone())
    );
    assert_eq!(store.ingested_run("/t/s.jsonl", Some("a2")).unwrap(), None);
    assert_eq!(store.ingested_runs().unwrap(), vec![main, sub, later]);
}

#[test]
fn a_corrupt_row_names_what_does_not_parse() {
    let row = |prefix: &str| -> SourceRow {
        (
            1,
            "/t/a.jsonl".into(),
            1,
            "/t".into(),
            -1,
            prefix.into(),
            0,
            0,
            None,
            false,
            0,
        )
    };
    let err = source(row("zz")).unwrap_err();
    assert!(
        err.to_string().contains("prefix hash of transcript source"),
        "{err}"
    );
    // A negative count reads as none.
    let ok = source(row(&Digest::ZERO.to_hex())).unwrap();
    assert_eq!(ok.position.offset, 0);
    assert_eq!(sql_count(u64::MAX), i64::MAX);
    assert!(address("x", 1).is_err());
    assert!(address(&writer(1).to_string(), 0).is_err());
}

#[test]
fn a_place_whose_kind_does_not_parse_is_corrupt() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let a = store.start_generation("/t/a.jsonl", "/t").unwrap();
    store
        .append_lines(
            writer(1),
            &[event(EventKind::TranscriptLine, 1)],
            &[place(1, None)],
            &[true],
            a.id,
            &position(10, 1),
        )
        .unwrap();
    store
        .conn
        .execute("UPDATE events SET kind = 'nothing'", [])
        .unwrap();

    assert!(store.placed(a.id).is_err());
}

#[test]
fn a_run_whose_writer_does_not_parse_is_corrupt() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);
    store
        .conn
        .execute(
            "INSERT INTO ingested_runs (writer, path, harness_session) VALUES ('x', 'p', 's')",
            [],
        )
        .unwrap();

    assert!(store.ingested_runs().is_err());
}

#[test]
fn a_run_is_named_by_its_harness_session_and_a_subagent_by_its_agent_id_too() {
    let run = |agent_id: Option<&str>| IngestedRun {
        writer: WriterId::derive(&[1; 32]),
        path: "/t/s.jsonl".into(),
        harness_session: "s1".into(),
        agent_id: agent_id.map(str::to_owned),
    };

    assert_eq!(run(None).run_name(), "s1");
    assert_eq!(run(Some("a7")).run_name(), "s1/a7");
}

#[test]
fn two_sources_of_one_directory_that_share_a_purged_uuid_name_it_once() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let a = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let b = store.start_generation("/t/b.jsonl", "/t").unwrap();
    store
        .advance_refusing(a.id, &position(10, 1), &[place(1, Some("shared"))])
        .unwrap();
    store
        .advance_refusing(b.id, &position(10, 1), &[place(1, Some("shared"))])
        .unwrap();

    assert_eq!(
        store.purged_lines("/t").unwrap().uuids,
        BTreeSet::from(["shared".to_owned()])
    );
}

/// A store whose residue table lacks the columns the reads name.
fn without_residue_columns(store: &Store) {
    store
        .conn
        .execute_batch(
            "DROP INDEX transcript_purged_copies_uuid;
             DROP TABLE transcript_purged_copies;
             CREATE TABLE transcript_purged_copies (
                 source INTEGER PRIMARY KEY
             ) STRICT, WITHOUT ROWID;",
        )
        .unwrap();
}

#[test]
fn a_residue_table_without_places_makes_the_residue_unreadable() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let source = store.start_generation("/t/a.jsonl", "/t").unwrap();
    without_residue_columns(&store);

    assert!(store.purged_places(source.id).is_err());
}

#[test]
fn a_residue_table_without_uuids_makes_the_directory_uuids_unreadable() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.start_generation("/t/a.jsonl", "/t").unwrap();
    without_residue_columns(&store);

    assert!(store.purged_lines("/t").is_err());
}

#[test]
fn a_purged_line_whose_span_cannot_be_read_makes_the_source_unreadable() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.start_generation("/t/a.jsonl", "/t").unwrap();
    store
        .conn
        .execute_batch(
            "DROP INDEX transcript_purged_copies_uuid;
             DROP TABLE transcript_purged_copies;
             CREATE TABLE transcript_purged_copies (
                 source INTEGER, line INTEGER, byte_offset, byte_length, uuid TEXT
             );
             INSERT INTO transcript_purged_copies VALUES (1, 1, 'x', 4, NULL);",
        )
        .unwrap();

    assert!(store.source("/t/a.jsonl").is_err());
}

/// How SQLite plans `query`, one step a line.
fn plan(store: &Store, query: &str) -> String {
    let mut statement = store
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {query}"))
        .unwrap();
    let steps = statement
        .query_map([], |row| row.get::<_, String>(3))
        .unwrap();

    steps.map(Result::unwrap).collect::<Vec<_>>().join("\n")
}

#[test]
fn the_purged_spans_of_one_source_are_read_by_its_key_never_by_scanning_every_source() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);

    let plan = plan(&store, &format!("{PURGED_SPANS} WHERE source = 7"));

    assert!(
        plan.contains("SEARCH transcript_purged_copies USING PRIMARY KEY (source=?)"),
        "{plan}"
    );
}

#[test]
fn another_source_shares_a_transcript_directory_only_when_one_lies_there() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.start_generation("/t/a.jsonl", "/t").unwrap();
    store.start_generation("/t/a.jsonl", "/t").unwrap();
    store.start_generation("/u/b.jsonl", "/u").unwrap();

    assert!(!store.shares_directory("/t", "/t/a.jsonl").unwrap());
    assert!(store.shares_directory("/t", "/t/c.jsonl").unwrap());
    assert!(!store.shares_directory("/v", "/v/c.jsonl").unwrap());
}

#[test]
fn listing_the_sources_gives_each_its_own_purged_spans_in_offset_order() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let a = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let b = store.start_generation("/t/b.jsonl", "/t").unwrap();
    store.start_generation("/t/c.jsonl", "/t").unwrap();
    store
        .advance_refusing(
            a.id,
            &position(20, 2),
            &[place(2, Some("u2")), place(1, Some("u1"))],
        )
        .unwrap();
    store
        .advance_refusing(b.id, &position(10, 1), &[place(1, Some("u3"))])
        .unwrap();

    let spans: Vec<(String, Vec<u64>)> = store
        .sources()
        .unwrap()
        .into_iter()
        .map(|s| (s.path, s.purged.iter().map(|span| span.offset).collect()))
        .collect();

    assert_eq!(
        spans,
        [
            ("/t/a.jsonl".to_owned(), vec![0, 10]),
            ("/t/b.jsonl".to_owned(), vec![0]),
            ("/t/c.jsonl".to_owned(), vec![]),
        ]
    );
}

#[test]
fn a_source_holds_a_purged_line_without_uuid_in_any_of_its_generations_only() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let first = store.start_generation("/t/a.jsonl", "/t").unwrap();
    let kept = store.start_generation("/t/b.jsonl", "/t").unwrap();
    store
        .advance_refusing(first.id, &position(10, 1), &[place(1, None)])
        .unwrap();
    store
        .advance_refusing(kept.id, &position(10, 1), &[place(1, Some("u1"))])
        .unwrap();
    store.start_generation("/t/a.jsonl", "/t").unwrap();

    assert!(
        store.purged_without_uuid("/t/a.jsonl").unwrap(),
        "an earlier generation's counts"
    );
    assert!(
        !store.purged_without_uuid("/t/b.jsonl").unwrap(),
        "its purged line keeps its uuid, and the other source's is not its own"
    );
    assert!(!store.purged_without_uuid("/t/never.jsonl").unwrap());
}

#[test]
fn a_span_zeroed_after_the_hash_began_is_taken_as_zeros() {
    let span = |offset| Span { offset, length: 1 };
    let given = [span(1)];
    let mut hash = Zeroed::new(&given);
    hash.update(b"ab");
    hash.zero(span(4));
    hash.zero(span(2));
    hash.update(b"cdef");

    assert_eq!(hash.digest(), Digest::of(&[b"a\0\0d\0f"]));
}

mod zeroed;
