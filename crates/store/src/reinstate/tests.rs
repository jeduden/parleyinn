use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use rusqlite::types::Value as Sql;
use serde_json::json;
use testkit::TempDir;

use super::*;
use crate::payload::{Disk, OsDisk, name};
use crate::search_index::slot_of;
use crate::{Erase, RoomId, SeatId};

mod failed;
mod long_lines;
mod owed;
mod refused;

use refused::refused;

/// The payload threshold of the stores here, unless a test names one.
const THRESHOLD: usize = 64;

/// The writer of the device seat that records a backup restore.
fn device() -> WriterId {
    writer(9)
}

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn seq(n: u64) -> Seq {
    Seq::new(n).unwrap()
}

/// A seat of `writer` in the room of the byte `room`.
fn seat(writer: WriterId, room: u8) -> StoredSeat {
    let room = RoomId::derive(&[room; 32], &[room; 16]);
    StoredSeat {
        writer,
        seat: SeatId::derive(&room, writer.digest().as_bytes()),
        room,
        certificate: json!({"writer": writer.to_string()}),
    }
}

/// A transcript line of `text` under the commitment key of the byte
/// `key`, which names its payload.
fn line(text: &str, key: u8) -> NewEvent {
    NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: Provenance::Web,
        content: json!({"line": key, "text": text}),
        commitment_key: CommitmentKey::from_bytes([key; 32]),
        transcript_timestamp: Some(format!("2026-01-01T00:00:{:02}Z", key % 60)),
    }
}

/// A text whose line goes to the payload store.
fn long(word: &str) -> String {
    format!("{word} ").repeat(THRESHOLD)
}

/// An event the device seat records of a backup restore.
fn recorded(key: u8) -> NewEvent {
    NewEvent {
        kind: EventKind::PrincipalAct,
        provenance: Provenance::Structural,
        content: json!({"act": key}),
        commitment_key: CommitmentKey::from_bytes([key; 32]),
        transcript_timestamp: None,
    }
}

/// The store in the directory `name` of `dir`, made when missing.
fn open(dir: &TempDir, name: &str) -> Store {
    let home = dir.path().join(name);
    fs::create_dir_all(&home).unwrap();

    Store::open(&home.join("store.db"))
        .unwrap()
        .with_payload_threshold(THRESHOLD)
}

/// A home with its device seat, which has recorded one event.
fn home(dir: &TempDir) -> Store {
    let mut store = open(dir, "home");
    store.add_seat(&seat(device(), 9)).unwrap();
    store.append(device(), &[recorded(90)]).unwrap();
    store
}

/// A copy of `source`, open for reading alone, in the directory `name`
/// of `dir`.
fn copy_of(dir: &TempDir, source: &Store, name: &str) -> Store {
    let dest = dir.path().join(name);
    fs::create_dir(&dest).unwrap();
    source.copy_to(&dest, || Ok::<_, StoreError>(())).unwrap();

    Store::open_read_only(&dest.join("store.db")).unwrap()
}

/// A copy of two writers of one room, which cite each other's heads:
/// writer 1 has a payload and a purged range, writer 2 the tombstone.
fn mixed(dir: &TempDir) -> Store {
    let mut source = open(dir, "source");
    for n in [1, 2] {
        source.add_seat(&seat(writer(n), 1)).unwrap();
    }
    let lines = [
        line("alpha", 1),
        line(&long("beta"), 2),
        line("gamma", 3),
        line(&long("delta"), 4),
    ];
    source.append(writer(1), &lines).unwrap();
    source.append(writer(2), &[line("epsilon", 5)]).unwrap();
    source.append(writer(1), &[line("zeta", 6)]).unwrap();
    let purged = Erase {
        writer: writer(1),
        first: seq(3),
        last: seq(4),
    };
    source.purge(writer(2), &[recorded(7)], &[purged]).unwrap();

    copy_of(dir, &source, "copy")
}

/// A copy, in `dir`, of a store whose writer 1 holds `texts`, each under
/// the commitment key of its seq.
fn copy_with(dir: &TempDir, name: &str, texts: &[&str]) -> Store {
    let mut source = open(dir, &format!("{name} source"));
    let lines: Vec<NewEvent> = texts.iter().zip(1..).map(|(t, n)| line(t, n)).collect();
    source.append(writer(1), &lines).unwrap();

    copy_of(dir, &source, name)
}

/// The range of `writer` from `first` to `last`.
fn range(writer: WriterId, first: u64, last: u64) -> Reinstate {
    Reinstate {
        writer,
        first: seq(first),
        last: seq(last),
    }
}

/// The seats of `writers` and every event the copy holds of them.
fn all_of(copy: &Store, writers: &[WriterId]) -> Reinstated {
    let newest = |w: &WriterId| copy.head(*w).unwrap().map(|last| (*w, last));

    Reinstated {
        seats: writers
            .iter()
            .map(|w| copy.seat(*w).unwrap().unwrap())
            .collect(),
        ranges: writers
            .iter()
            .filter_map(newest)
            .map(|(w, last)| range(w, 1, last.get()))
            .collect(),
    }
}

/// A disk whose operation `op` fails the one time `left` counts down
/// to, a write after half its bytes.
struct Broken {
    op: &'static str,
    left: AtomicUsize,
}

impl Broken {
    /// A disk whose `nth` call of `op` fails.
    fn at(op: &'static str, nth: usize) -> Box<Self> {
        Box::new(Self {
            op,
            left: AtomicUsize::new(nth),
        })
    }

    /// Fails when this call of `op` is the one to.
    fn step(&self, op: &str) -> io::Result<()> {
        if op == self.op && self.left.fetch_sub(1, Ordering::Relaxed) == 1 {
            return Err(io::Error::other(format!("no {op}")));
        }

        Ok(())
    }
}

impl Disk for Broken {
    fn write_synced(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        OsDisk.write_synced(path, &bytes[..bytes.len() / 2])?;
        self.step("write")?;
        OsDisk.write_synced(path, bytes)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.step("rename")?;
        OsDisk.rename(from, to)
    }

    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        self.step("sync")?;
        OsDisk.sync_dir(dir)
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        OsDisk.read(path)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        self.step("remove")?;
        OsDisk.remove(path)
    }
}

/// A check that finds nothing wrong.
fn fine(_: &Store) -> Result<(), StoreError> {
    Ok(())
}

/// Each row of `query`, every column as the store holds it.
fn rows(store: &Store, query: &str) -> Vec<Vec<Sql>> {
    let mut statement = store.conn.prepare(query).unwrap();
    let columns = statement.column_count();
    let rows = statement
        .query_map([], |r| (0..columns).map(|i| r.get(i)).collect())
        .unwrap();

    rows.collect::<Result<_, _>>().unwrap()
}

/// Every row `table` holds of `writer`.
fn rows_of(store: &Store, table: &str, writer: WriterId) -> Vec<Vec<Sql>> {
    rows(
        store,
        &format!("SELECT * FROM {table} WHERE writer = '{writer}' ORDER BY 1, 2, 3"),
    )
}

/// The name and bytes of each file of the payload store beside `store`.
fn payload_files(store: &Store) -> Vec<(PathBuf, Vec<u8>)> {
    let dir = Path::new(store.conn.path().unwrap()).with_file_name("payloads");
    let held = match fs::read_dir(dir) {
        Ok(held) => Some(held),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => panic!("the payload store does not read: {e}"),
    };
    let mut files: Vec<_> = held
        .into_iter()
        .flatten()
        .map(|e| e.unwrap().path())
        .map(|p| (PathBuf::from(p.file_name().unwrap()), fs::read(&p).unwrap()))
        .collect();
    files.sort();
    files
}

/// All `store` holds: the rows of its every table, the search index's
/// digest and writers, and its payload files.
#[derive(Debug, PartialEq)]
struct Whole {
    tables: Vec<(String, Vec<Vec<Sql>>)>,
    index: String,
    payloads: Vec<(PathBuf, Vec<u8>)>,
}

fn whole(store: &Store) -> Whole {
    let names = rows(
        store,
        "SELECT name FROM main.sqlite_master WHERE type = 'table'
         UNION SELECT 'search_writers' ORDER BY 1",
    );
    let tables = names
        .into_iter()
        .map(|row| match &row[0] {
            Sql::Text(name) => {
                let held = rows(store, &format!("SELECT * FROM {name} ORDER BY 1, 2"));
                (name.clone(), held)
            }
            other => panic!("a table is named {other:?}"),
        })
        .collect();

    Whole {
        tables,
        index: store.search_index_digest().unwrap().to_string(),
        payloads: payload_files(store),
    }
}

#[test]
fn a_reinstated_writer_is_the_copy_s_row_by_row() {
    let dir = TempDir::new().unwrap();
    let copy = mixed(&dir);
    let mut home = home(&dir);
    let writers = [writer(1), writer(2)];
    let erased: Vec<bool> = copy
        .hashes(writer(1))
        .unwrap()
        .iter()
        .map(|h| h.erased)
        .collect();
    assert_eq!(erased, [false, false, true, true, false]);
    assert_eq!(payload_files(&copy).len(), 1);
    assert!(
        writers
            .iter()
            .all(|w| !rows_of(&copy, "event_heads", *w).is_empty())
    );

    let appended = home
        .reinstate(
            &copy,
            &all_of(&copy, &writers),
            device(),
            &[recorded(91)],
            &[],
            fine,
        )
        .unwrap();

    assert_eq!(appended, [Address::new(device(), seq(2))]);
    for w in writers {
        for table in [
            "seats",
            "events",
            "event_heads",
            "segments",
            "search_writers",
        ] {
            assert_eq!(
                rows_of(&home, table, w),
                rows_of(&copy, table, w),
                "{table}"
            );
        }
        assert_eq!(home.log(w).unwrap(), copy.log(w).unwrap());
    }
    assert_eq!(payload_files(&home), payload_files(&copy));
    assert_eq!(
        home.event(appended[0]).unwrap().unwrap().content,
        Some(json!({"act": 91}))
    );
}

/// The first and last seq of each segment `store` holds of `writer`, all
/// of them closed.
fn closed_segments(store: &Store, writer: WriterId) -> Vec<(u64, u64)> {
    let segments = store.segments(writer).unwrap();
    assert!(segments.iter().all(|s| s.closed), "{segments:?}");

    segments
        .iter()
        .map(|s| (s.first.get(), s.last.get()))
        .collect()
}

#[test]
fn a_writer_held_in_part_is_extended_and_its_open_segment_closed() {
    let dir = TempDir::new().unwrap();
    let copy = copy_with(&dir, "copy", &["one", "two", &long("three")]);
    let mut home = home(&dir);
    home.append_open(writer(1), &[line("one", 1)]).unwrap();
    let taken = Reinstated {
        seats: Vec::new(),
        ranges: vec![range(writer(1), 2, 3)],
    };

    home.reinstate(&copy, &taken, device(), &[], &[], fine)
        .unwrap();

    assert_eq!(home.log(writer(1)).unwrap(), copy.log(writer(1)).unwrap());
    assert_eq!(closed_segments(&home, writer(1)), [(1, 1), (2, 3)]);
    assert!(home.search_index_is_derived(&|| true).unwrap());
}

/// Takes `ranges` of `copy` alone into `home`, recording nothing.
fn take(home: &mut Store, copy: &Store, ranges: Vec<Reinstate>) {
    let taken = Reinstated {
        seats: Vec::new(),
        ranges,
    };
    let appended = home
        .reinstate(copy, &taken, device(), &[], &[], fine)
        .unwrap();

    assert_eq!(appended, []);
}

#[test]
fn a_range_of_several_chunks_is_reinstated_whole() {
    let dir = TempDir::new().unwrap();
    let texts: Vec<String> = (1..=250).map(|n| format!("text {n}")).collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let copy = copy_with(&dir, "copy", &texts);
    let mut home = home(&dir);
    assert!(texts.len() > 2 * CHUNK as usize);

    take(&mut home, &copy, vec![range(writer(1), 1, 250)]);

    assert_eq!(
        rows_of(&home, "events", writer(1)),
        rows_of(&copy, "events", writer(1))
    );
    assert!(home.search_index_is_derived(&|| true).unwrap());
}

#[test]
fn a_seat_without_events_is_reinstated_and_holds_no_slot() {
    let dir = TempDir::new().unwrap();
    let mut source = open(&dir, "source");
    source.add_seat(&seat(writer(3), 1)).unwrap();
    let copy = copy_of(&dir, &source, "copy");
    let mut home = home(&dir);
    let taken = all_of(&copy, &[writer(3)]);
    assert_eq!(taken.ranges, []);

    let appended = home
        .reinstate(&copy, &taken, device(), &[recorded(91)], &[], fine)
        .unwrap();

    assert_eq!(appended, [Address::new(device(), seq(2))]);
    assert_eq!(home.seat(writer(3)).unwrap(), Some(seat(writer(3), 1)));
    assert_eq!(home.segments(writer(3)).unwrap(), []);
    assert_eq!(
        rows_of(&home, "search_writers", writer(3)),
        [] as [Vec<Sql>; 0]
    );
    assert!(home.search_index_is_derived(&|| true).unwrap());
}

#[test]
fn the_copy_s_segments_are_cut_to_the_range_and_closed() {
    let dir = TempDir::new().unwrap();
    let mut source = open(&dir, "source");
    let lines = |keys: std::ops::RangeInclusive<u8>| -> Vec<NewEvent> {
        keys.map(|key| line("text", key)).collect()
    };
    source.append(writer(1), &lines(1..=2)).unwrap();
    source.append(writer(1), &lines(3..=5)).unwrap();
    source.append_open(writer(1), &lines(6..=6)).unwrap();
    let copy = copy_of(&dir, &source, "copy");
    let mut home = home(&dir);

    take(&mut home, &copy, vec![range(writer(1), 1, 3)]);
    assert_eq!(closed_segments(&home, writer(1)), [(1, 2), (3, 3)]);
    take(&mut home, &copy, vec![range(writer(1), 4, 6)]);

    assert_eq!(
        closed_segments(&home, writer(1)),
        [(1, 2), (3, 3), (4, 5), (6, 6)]
    );
    assert_eq!(home.log(writer(1)).unwrap(), copy.log(writer(1)).unwrap());
}

/// A writer id that shares its search index slot with writer 1's: the
/// same first five bytes, then `tail`.
fn sharing_the_slot(tail: u8) -> WriterId {
    let mut bytes = *writer(1).digest().as_bytes();
    bytes[5..].fill(tail);
    let digest = record::digest::Digest::from_bytes(bytes);

    WriterId::parse(&digest.to_hex()).unwrap()
}

#[test]
fn the_search_index_is_the_one_a_rebuild_derives() {
    let dir = TempDir::new().unwrap();
    let copy = mixed(&dir);
    let mut home = home(&dir);
    let taken = all_of(&copy, &[writer(1), writer(2)]);
    home.reinstate(&copy, &taken, device(), &[recorded(91)], &[], fine)
        .unwrap();

    let kept = home.search_index_digest().unwrap();
    home.rebuild_search_index().unwrap();
    assert_eq!(home.search_index_digest().unwrap(), kept);
}

/// A copy of a writer that shares its search index slot with writer 1,
/// the smaller of the two for tail 0 and the greater for tail 255, and of
/// writer 1.
fn one_slot(dir: &TempDir, tail: u8) -> (WriterId, Store) {
    let other = sharing_the_slot(tail);
    assert_eq!(slot_of(other), slot_of(writer(1)));
    let mut source = open(dir, &format!("source {tail}"));
    source.append(other, &[line("shared", 40)]).unwrap();
    source.append(writer(1), &[line("mine", 41)]).unwrap();
    let copy = copy_of(dir, &source, &format!("copy {tail}"));

    (other, copy)
}

#[test]
fn a_writer_whose_search_index_slot_another_holds_is_refused() {
    for tail in [0, 255] {
        let dir = TempDir::new().unwrap();
        let (other, copy) = one_slot(&dir, tail);
        for (first, then) in [(writer(1), other), (other, writer(1))] {
            let mut home = open(&dir, &format!("home {tail} {then}"));
            home.append(device(), &[recorded(90)]).unwrap();
            let [first, then_range] = [first, then].map(|w| range(w, 1, 1));
            // Whether the holder came before or comes with it.
            let both = refused(&mut home, &copy, vec![first, then_range]);
            take(&mut home, &copy, vec![first]);
            let held = refused(&mut home, &copy, vec![then_range]);

            for err in [both, held] {
                assert_eq!(
                    err.to_string(),
                    format!(
                        "writer {} holds the search index slot of writer {then}, of the copy",
                        first.writer
                    )
                );
            }
        }
    }
}

#[test]
fn this_store_s_own_threshold_decides_where_content_lives() {
    let what = |s: Stored| (s.link, s.content, s.commitment_key, s.transcript_timestamp);
    for (threshold, payloads) in [(1 << 20, 0), (0, 2)] {
        let dir = TempDir::new().unwrap();
        let copy = copy_with(&dir, "copy", &["one", &long("two")]);
        assert_eq!(payload_files(&copy).len(), 1);
        let mut home = home(&dir).with_payload_threshold(threshold);

        take(&mut home, &copy, vec![range(writer(1), 1, 2)]);

        let events = |store: &Store| -> Vec<_> {
            store
                .log(writer(1))
                .unwrap()
                .into_iter()
                .map(what)
                .collect()
        };
        assert_eq!(events(&home), events(&copy));
        assert_eq!(payload_files(&home).len(), payloads);
    }
}

#[test]
fn a_check_reads_the_store_with_all_of_it_in_before_any_other_does() {
    let dir = TempDir::new().unwrap();
    let copy = mixed(&dir);
    let mut home = home(&dir);
    let other = open(&dir, "home");
    let taken = all_of(&copy, &[writer(1), writer(2)]);
    let mut seen = None;

    home.reinstate(&copy, &taken, device(), &[recorded(91)], &[], |store| {
        // A read that begins a transaction of its own cannot run here.
        let nested = store.search_index_is_derived(&|| true).unwrap_err();
        assert!(matches!(nested, StoreError::Sqlite(_)), "{nested:?}");
        assert_eq!(
            nested.to_string(),
            "the store: cannot start a transaction within a transaction"
        );
        assert_eq!(other.log(writer(1))?, []);
        seen = Some(store.snapshot(|s| Ok((s.log(writer(1))?, s.head(device())?)))?);
        Ok::<_, StoreError>(())
    })
    .unwrap();

    assert_eq!(seen, Some((copy.log(writer(1)).unwrap(), Some(seq(2)))));
    assert_eq!(other.log(writer(1)).unwrap(), copy.log(writer(1)).unwrap());
}

/// The tables a node fills beside its record, of which a backup restore
/// takes nothing.
const BESIDE_THE_RECORD: [&str; 5] = [
    "transcript_sources",
    "transcript_places",
    "ingested_runs",
    "hook_observations",
    "origins",
];

/// Reads one line of the transcript at `path` into the log of `writer`,
/// an ingested run, holds a hook observation of it and keeps its origin.
fn ingest(store: &mut Store, writer: WriterId, path: &str) {
    let source = store.start_generation(path, "/transcripts").unwrap();
    let place = crate::Place {
        line: 1,
        offset: 0,
        length: 9,
        uuid: Some(path.to_owned()),
    };
    let position = crate::Position {
        offset: 9,
        lines: 1,
        seen: 9,
        ..crate::Position::start()
    };
    store
        .append_lines(
            writer,
            &[line("read", 1)],
            &[place],
            &[true],
            source.id,
            &position,
        )
        .unwrap();
    store
        .add_run(&crate::IngestedRun {
            writer,
            path: path.to_owned(),
            harness_session: path.to_owned(),
            agent_id: None,
        })
        .unwrap();
    store.hold_observation(&start_of(path), None).unwrap();
    store
        .replace_origins(&[(writer, path.to_owned())].into())
        .unwrap();
}

/// The hook observation of a harness session's start.
fn start_of(path: &str) -> crate::Observation {
    crate::Observation {
        hook: "SessionStart".to_owned(),
        harness_session: path.to_owned(),
        transcript_path: path.to_owned(),
        cwd: String::new(),
        offset: None,
        source: None,
        prompt_id: None,
        attended: false,
        ancestry: None,
        harness: None,
        at: 1,
        worktree_match: None,
        hook_order: None,
        worktree_digest: None,
    }
}

#[test]
fn nothing_beside_the_record_is_taken_from_the_copy() {
    let dir = TempDir::new().unwrap();
    let mut source = open(&dir, "source");
    ingest(&mut source, writer(1), "of the copy");
    let copy = copy_of(&dir, &source, "copy");
    let mut home = home(&dir);
    ingest(&mut home, writer(3), "of the home");
    let beside = |store: &Store| {
        BESIDE_THE_RECORD.map(|t| rows(store, &format!("SELECT * FROM {t} ORDER BY 1, 2")))
    };
    let before = beside(&home);
    assert!(beside(&copy).iter().all(|held| held.len() == 1));

    take(&mut home, &copy, vec![range(writer(1), 1, 1)]);

    assert_eq!(home.log(writer(1)).unwrap(), copy.log(writer(1)).unwrap());
    assert_eq!(beside(&home), before);
}
