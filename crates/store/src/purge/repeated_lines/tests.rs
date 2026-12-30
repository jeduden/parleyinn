use record::commitment::CommitmentKey;
use record::event::Provenance;
use record::id::{Seq, WriterId};
use serde_json::json;
use testkit::TempDir;

use super::*;
use crate::{NewEvent, Place, Position, Scan};

const A: &str = "/t/a.jsonl";
const B: &str = "/t/b.jsonl";

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn at(w: u8, seq: u64) -> Address {
    Address::new(writer(w), Seq::new(seq).unwrap())
}

fn range(w: u8, first: u64, last: u64) -> Erase {
    Erase {
        writer: writer(w),
        first: Seq::new(first).unwrap(),
        last: Seq::new(last).unwrap(),
    }
}

fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("store.db"))
        .unwrap()
        .with_payload_threshold(200)
}

/// Appends to writer `w`, from a new generation of the transcript `path`
/// in `directory`, a line of each kind, `uuid` and text in `lines`.
fn append(
    store: &mut Store,
    w: u8,
    (path, directory): (&str, &str),
    lines: &[(EventKind, Option<&str>, &str)],
) {
    let source = store.start_generation(path, directory).unwrap();
    let events: Vec<NewEvent> = lines
        .iter()
        .map(|(kind, _, text)| NewEvent {
            kind: *kind,
            provenance: Provenance::User,
            content: json!({"text": text}),
            commitment_key: CommitmentKey::from_bytes([w; 32]),
            transcript_timestamp: None,
        })
        .collect();
    let places: Vec<Place> = (1..)
        .zip(lines)
        .map(|(n, (_, uuid, _))| Place {
            line: n,
            offset: (n - 1) * 4,
            length: 4,
            uuid: uuid.map(str::to_owned),
        })
        .collect();
    let position = Position {
        offset: places.len() as u64 * 4,
        lines: places.len() as u64,
        ..Position::start()
    };
    let closes = vec![false; lines.len()];
    store
        .append_lines(writer(w), &events, &places, &closes, source.id, &position)
        .unwrap();
}

const LINE: EventKind = EventKind::TranscriptLine;

/// The pairs `range` gives, each with both texts, and how many events
/// could not be read.
fn pairs(store: &Store, range: &Erase) -> (Vec<(Address, Address, String)>, usize) {
    let mut found = Vec::new();
    let unread = store
        .repeated_lines(range, &|_| false, &mut |(line, was), (other, is)| {
            let texts = format!("{} {}", was["text"], is["text"]);
            found.push((line, other, texts.replace('"', "")));
            true
        })
        .unwrap();
    found.sort();

    (found, unread.len())
}

/// REC-04, REC-07: another writer's, another generation's and the same
/// source's, whatever each holds.
#[test]
fn a_line_is_paired_with_each_other_of_its_uuid_in_its_directory() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let line = |uuid, text| (LINE, Some(uuid), text);
    let first = [line("u1", "one"), line("u2", "two"), line("u1", "again")];
    append(&mut store, 1, (A, "/t"), &first);
    append(&mut store, 1, (A, "/t"), &[line("u1", "rewritten")]);
    let unparsed = (EventKind::UnparsedLine, Some("u1"), "forked");
    append(&mut store, 2, (B, "/t"), &[unparsed]);

    let (found, unread) = pairs(&store, &range(1, 1, 2));

    let mut want = [
        (at(1, 1), at(1, 3), "one again".to_owned()),
        (at(1, 1), at(1, 4), "one rewritten".to_owned()),
        (at(1, 1), at(2, 1), "one forked".to_owned()),
    ];
    want.sort();
    assert_eq!((found.as_slice(), unread), (want.as_slice(), 0));
}

#[test]
fn neither_a_repeat_reference_nor_another_directory_s_nor_one_without_a_uuid_is_paired() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let reference = (EventKind::RepeatReference, Some("u2"), "ref");
    let lines = [(LINE, Some("u1"), "one"), (LINE, None, "bare"), reference];
    append(&mut store, 1, (A, "/t"), &lines);
    let lines = [
        (EventKind::RepeatReference, Some("u1"), "ref"),
        (LINE, None, "bare"),
        (LINE, Some("u2"), "two"),
    ];
    append(&mut store, 2, (B, "/t"), &lines);
    append(
        &mut store,
        3,
        ("/u/c.jsonl", "/u"),
        &[(LINE, Some("u1"), "one")],
    );

    assert_eq!(pairs(&store, &range(1, 1, 3)), (Vec::new(), 0));
}

/// A line whose payload is gone, so that reading it would count it.
#[test]
fn a_line_the_purge_takes_already_is_not_read() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let long = "x".repeat(300);
    append(&mut store, 1, (A, "/t"), &[(LINE, Some("u1"), "one")]);
    append(&mut store, 2, (B, "/t"), &[(LINE, Some("u1"), &long)]);
    std::fs::remove_dir_all(dir.path().join("payloads")).unwrap();
    assert_eq!(pairs(&store, &range(1, 1, 1)), (Vec::new(), 1));

    let goes = |address| address == at(2, 1);
    let unread = store.repeated_lines(&range(1, 1, 1), &goes, &mut |_, _| panic!("read"));

    assert!(unread.unwrap().is_empty());
}

/// I6: whichever of the two it is, one event that cannot be read is one.
#[test]
fn each_event_that_cannot_be_read_or_compared_is_returned_once() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let long = "x".repeat(300);
    let short = [(LINE, Some("u1"), "one")];
    append(&mut store, 1, (A, "/t"), &[(LINE, Some("u1"), &long)]);
    append(&mut store, 2, (B, "/t"), &short);
    append(&mut store, 3, ("/t/c.jsonl", "/t"), &short);
    std::fs::remove_dir_all(dir.path().join("payloads")).unwrap();

    assert_eq!(pairs(&store, &range(1, 1, 1)), (Vec::new(), 1), "the line");
    let (found, unread) = pairs(&store, &range(2, 1, 1));
    assert_eq!((found.len(), unread), (1, 1), "one of its two others");
    let refused = store.repeated_lines(&range(2, 1, 1), &|_| false, &mut |_, _| false);
    assert_eq!(refused.unwrap().len(), 2);

    let unsupported = "UPDATE segments SET format_version = 99 WHERE writer = ?1";
    let args = [writer(3).to_string()];
    store.conn.execute(unsupported, args).unwrap();
    assert_eq!(pairs(&store, &range(2, 1, 1)), (Vec::new(), 2));
    assert_eq!(pairs(&store, &range(3, 1, 1)), (Vec::new(), 1));
}

#[test]
fn a_range_holds_its_first_to_its_last_seq_of_its_own_writer() {
    let two_to_three = range(1, 2, 3);
    let held = |w| [1, 2, 3, 4].map(|n| two_to_three.holds(at(w, n)));

    assert_eq!(held(1), [false, true, true, false]);
    assert_eq!(held(2), [false; 4]);
}

fn scanned(store: &Store) -> Scan {
    let mut scan = Scan::new(&LINES, "no line holds this");
    store.scan(&mut scan, &mut |_, _, _| true).unwrap();

    scan
}

#[test]
fn a_line_of_a_purged_uuid_recorded_since_the_scan_overtakes_the_purge_unless_it_goes_too() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let line = |uuid| [(LINE, Some(uuid), "one")];
    append(&mut store, 1, (A, "/t"), &line("u1"));
    let mut scan = scanned(&store);
    append(&mut store, 2, (B, "/t"), &line("u2"));
    append(&mut store, 4, ("/u/d.jsonl", "/u"), &line("u1"));
    let overtaken = |store: &Store, scan: &Scan, ranges: &[Erase]| {
        let overtaken = scan.overtaken(&store.conn, &store.payloads, ranges);
        overtaken.unwrap()
    };
    let one = range(1, 1, 1);
    assert!(!overtaken(&store, &scan, &[one]), "no other of its uuid");

    append(&mut store, 3, ("/t/c.jsonl", "/t"), &line("u1"));
    assert!(overtaken(&store, &scan, &[one]));
    assert!(!overtaken(&store, &scan, &[one, range(3, 1, 1)]));
    assert!(!overtaken(&store, &scan, &[range(2, 1, 1)]));
    let purge = store.purge_unless_overtaken(writer(9), &[], &[one], &[], Some(&scan), &|_| vec![]);
    assert!(matches!(purge, Err(StoreError::Overtaken)));

    store.scan(&mut scan, &mut |_, _, _| true).unwrap();
    assert!(!overtaken(&store, &scan, &[one]), "it was read");
}

/// Two lines of one `uuid`, one of which cannot be told: whichever it is,
/// the purge is overtaken, so its caller looks for copies again.
#[test]
fn a_line_recorded_since_beside_one_that_cannot_be_told_overtakes_the_purge() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let line = [(LINE, Some("u1"), "one")];
    append(&mut store, 1, (A, "/t"), &line);
    let scan = scanned(&store);
    append(&mut store, 2, (B, "/t"), &line);
    let damage = "UPDATE events SET writer = 'no writer' WHERE writer = ?1";
    let args = [writer(1).to_string()];
    store.conn.execute(damage, args).unwrap();

    let other = [range(5, 1, 1)];

    assert!(recorded_since(&store.conn, scan.read, &other).unwrap());
    let both = [range(2, 1, 1)];
    assert!(!recorded_since(&store.conn, scan.read, &both).unwrap());

    let repair = "UPDATE events SET writer = ?1 WHERE writer = 'no writer'";
    let args = [writer(1).to_string()];
    store.conn.execute(repair, args).unwrap();
    let args = [writer(2).to_string()];
    store.conn.execute(damage, args).unwrap();
    let old = [range(1, 1, 1)];
    assert!(recorded_since(&store.conn, scan.read, &old).unwrap());
}

/// How SQLite plans `query`, one step a line.
fn plan(store: &Store, query: &str) -> String {
    let explained = format!("EXPLAIN QUERY PLAN {query}");
    let mut statement = store.conn.prepare(&explained).unwrap();
    let steps = statement
        .raw_query()
        .mapped(|row| row.get::<_, String>(3))
        .collect::<Result<Vec<_>, _>>();

    steps.unwrap().join("\n")
}

/// SEC-31: a purge of one line in a store of many probes the index once.
#[test]
fn the_other_lines_of_a_uuid_are_found_by_its_index_never_by_a_scan() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);

    for query in [REPEATED, RECORDED_SINCE] {
        let plan = plan(&store, query);
        assert!(!plan.contains("SCAN"), "{plan}");
        let index = "USING INDEX transcript_places_uuid (uuid=?)";
        assert!(plan.contains(index), "{plan}");
    }
}

#[test]
fn a_failing_store_is_returned() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);
    let drop = "DROP TABLE transcript_places";
    store.conn.execute_batch(drop).unwrap();

    let failed = store.repeated_lines(&range(1, 1, 1), &|_| false, &mut |_, _| true);

    assert!(matches!(failed, Err(StoreError::Sqlite(_))));
    let failed = recorded_since(&store.conn, 0, &[]);
    assert!(matches!(failed, Err(StoreError::Sqlite(_))));
}
