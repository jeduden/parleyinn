use std::mem::MaybeUninit;
use std::path::PathBuf;

use administration::act::{Act, record_in};
use administration::join::{JoinedOn, ask_at, joined_seats};
use key::certificate::SeatCertificate;
use key::random::OsEntropy;
use record::event::EventKind;
use record::id::{Address, SeatId, Seq};
use serde_json::{Value, json};
use testkit::TempDir;

use super::*;
use crate::tests::recall_results::{RECALL, called, envelope};

mod cut;

const SESSION: &str = "5e55a0de-0000-4000-8000-00000000000a";

fn home(dir: &TempDir) -> Home {
    Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap()
}

fn redactor() -> Redactor {
    Redactor::new(&[]).unwrap().0
}

/// The main run's transcript of [`SESSION`], holding `text`.
fn main_transcript(dir: &TempDir, text: &str) -> PathBuf {
    let path = dir.path().join(format!("{SESSION}.jsonl"));
    std::fs::write(&path, text).unwrap();
    path
}

fn line(n: u64) -> String {
    format!(
        "{}\n",
        json!({"type": "mode", "mode": "normal", "n": n, "uuid": format!("u{n}")})
    )
}

fn ingest(
    home: &Home,
    path: &Path,
    seats: &mut RunSeats,
    limit: Option<usize>,
) -> Option<Ingested> {
    ingest_live(
        home,
        path,
        &redactor(),
        &Inputs::default(),
        seats,
        limit,
        &mut OsEntropy,
        &|| false,
    )
    .unwrap()
}

/// The content of each event of `writer`.
fn contents(home: &Home, writer: WriterId) -> Vec<Value> {
    let store = Store::open(&home.store()).unwrap();
    store
        .log(writer)
        .unwrap()
        .into_iter()
        .map(|e| e.content.unwrap())
        .collect()
}

#[test]
fn each_complete_line_goes_to_a_run_seat_the_device_key_certified_no_ingest_seat() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = main_transcript(&dir, &format!("{}{}{{\"type\":", line(1), line(2)));
    let mut seats = RunSeats::default();

    let ingested = ingest(&home, &path, &mut seats, None).unwrap();

    assert_eq!(ingested.events, 2, "the line still written waits");
    let run = RunKey {
        agent_id: None,
        harness_session: SESSION.to_owned(),
    };
    assert_eq!(seats.writer(&run), Some(ingested.writer));
    assert_eq!(seats.runs(), [(run.clone(), ingested.writer)]);
    let store = Store::open(&home.store()).unwrap();
    let cert =
        SeatCertificate::from_value(&store.seat(ingested.writer).unwrap().unwrap().certificate)
            .unwrap();
    assert!(!cert.ingest_seat, "a run seat, so its events are witnessed");
    let rows = store.ingested_runs().unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.writer, r.run_name()))
            .collect::<Vec<_>>(),
        [(ingested.writer, SESSION.to_owned())],
        "the run's writer is recorded for a recall scoped to the run (RCL-05)"
    );
    assert!(
        !format!("{seats:?}").contains("key"),
        "only the runs show: {seats:?}"
    );

    std::fs::write(&path, format!("{}{}{}", line(1), line(2), line(3))).unwrap();
    let more = ingest(&home, &path, &mut seats, None).unwrap();
    assert_eq!((more.writer, more.events), (ingested.writer, 1));
    assert!(
        ingest(&home, &path, &mut seats, None).is_none(),
        "nothing new"
    );
}

#[test]
fn a_restarted_server_goes_on_in_a_new_run_seat_from_the_ingest_marker() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = main_transcript(&dir, &(1..=5).map(line).collect::<String>());
    let mut first = RunSeats::default();

    let stopped = ingest(&home, &path, &mut first, Some(3)).unwrap();
    let mut next = RunSeats::default();
    let resumed = ingest(&home, &path, &mut next, None).unwrap();

    assert_eq!((stopped.events, resumed.events), (3, 2));
    assert_ne!(stopped.writer, resumed.writer);
    let store = Store::open(&home.store()).unwrap();
    let mut rows: Vec<_> = store
        .ingested_runs()
        .unwrap()
        .into_iter()
        .map(|r| (r.writer, r.run_name()))
        .collect();
    rows.sort();
    let mut want = vec![
        (stopped.writer, SESSION.to_owned()),
        (resumed.writer, SESSION.to_owned()),
    ];
    want.sort();
    assert_eq!(rows, want, "both seats are the run's writers");
    let numbers: Vec<Value> = contents(&home, resumed.writer)
        .iter()
        .map(|c| c["line"].clone())
        .collect();
    assert_eq!(numbers, [json!(4), json!(5)]);
}

#[test]
fn parinn_ingest_past_a_servers_marker_goes_to_its_own_ingest_seat_never_the_run_seat() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = main_transcript(&dir, &(1..=5).map(line).collect::<String>());
    let stopped = ingest(&home, &path, &mut RunSeats::default(), Some(3)).unwrap();

    let cli = |at: &Path| {
        crate::ingest_with(&home, at, &redactor(), &Inputs::default(), &mut OsEntropy).unwrap()
    };
    let resumed = cli(&path);

    assert_eq!(resumed.events, 2);
    assert_ne!(resumed.writer, stopped.writer, "the run seat's key is gone");
    let store = Store::open(&home.store()).unwrap();
    let cert =
        SeatCertificate::from_value(&store.seat(resumed.writer).unwrap().unwrap().certificate)
            .unwrap();
    assert!(cert.ingest_seat, "so its events are ingested");
    assert_eq!(contents(&home, stopped.writer).len(), 3, "still witnessed");
    let numbers: Vec<Value> = contents(&home, resumed.writer)
        .iter()
        .map(|c| c["line"].clone())
        .collect();
    assert_eq!(numbers, [json!(4), json!(5)]);

    // Every later `parinn ingest` extends that ingest seat.
    std::fs::write(&path, (1..=6).map(line).collect::<String>()).unwrap();
    let later = cli(&path);
    assert_eq!((later.writer, later.events), (resumed.writer, 1));

    // A restarted server takes its own run seat past the marker.
    std::fs::write(&path, (1..=7).map(line).collect::<String>()).unwrap();
    let next = ingest(&home, &path, &mut RunSeats::default(), None).unwrap();
    assert_eq!(next.events, 1);
    assert!(![stopped.writer, resumed.writer].contains(&next.writer));
}

#[test]
fn a_held_hook_observation_lands_in_the_main_run_seat_where_its_hook_fired() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let two = format!("{}{}", line(1), line(2));
    let path = main_transcript(&dir, &format!("{two}{}", line(3)));
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let observation = store::Observation {
        hook: "SessionStart".to_owned(),
        harness_session: SESSION.to_owned(),
        transcript_path: path.to_string_lossy().into_owned(),
        cwd: "/w".to_owned(),
        offset: Some(two.len() as u64),
        source: Some("startup".to_owned()),
        prompt_id: None,
        attended: false,
        ancestry: Some((1, false)),
        harness: Some(7),
        at: 1,
        hook_order: None,
        worktree_digest: None,
        worktree_match: None,
    };
    store.hold_observation(&observation, None).unwrap();
    let mut late = observation.clone();
    late.offset = Some(10_000);
    store.hold_observation(&late, None).unwrap();
    drop(store);
    let mut seats = RunSeats::default();

    let ingested = ingest(&home, &path, &mut seats, None).unwrap();

    assert_eq!(
        ingested.observations, 1,
        "the later one waits for its offset"
    );
    let kinds: Vec<(Value, Value)> = contents(&home, ingested.writer)
        .iter()
        .map(|c| (c["line"].clone(), c["hook"].clone()))
        .collect();
    assert_eq!(
        kinds,
        [
            (json!(1), Value::Null),
            (json!(2), Value::Null),
            (Value::Null, json!("SessionStart")),
            (json!(3), Value::Null),
        ]
    );
    let store = Store::open(&home.store()).unwrap();
    let log = store.log(ingested.writer).unwrap();
    assert_eq!(log[2].link.header.kind, EventKind::HookObservation);
    let appended: Vec<bool> = store
        .hook_observations()
        .unwrap()
        .iter()
        .map(|h| h.appended)
        .collect();
    assert_eq!(appended, [true, false]);
    assert!(
        ingest(&home, &path, &mut seats, None).is_none(),
        "an observation whose hook fired past the lines waits"
    );
}

#[test]
fn a_witnessed_line_repeating_an_ingested_event_is_its_own_event() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = dir.path().join("parent.jsonl");
    std::fs::write(&parent, line(1)).unwrap();
    crate::ingest_path(&home, &parent, &redactor(), &mut OsEntropy).unwrap();
    let path = main_transcript(&dir, &format!("{}{}", line(1), line(2)));
    let mut seats = RunSeats::default();

    let ingested = ingest(&home, &path, &mut seats, None).unwrap();

    assert_eq!((ingested.events, ingested.references), (2, 0));
    assert_eq!(ingested.witnessed_repeats, 1);
    assert!(!ingested.held);
}

#[test]
fn an_ingest_that_got_ahead_refuses_the_append_behind_it() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = main_transcript(&dir, &(1..=4).map(line).collect::<String>());
    let mut seats = RunSeats::default();
    ingest(&home, &path, &mut seats, Some(2)).unwrap();
    crate::ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();

    assert!(
        ingest(&home, &path, &mut seats, Some(3)).is_none(),
        "another ingest read past what this one may"
    );
    assert!(ingest(&home, &path, &mut seats, None).is_none());
}

#[test]
fn a_link_swapped_in_for_a_transcript_is_refused() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let secret = dir.path().join("id_ed25519");
    std::fs::write(&secret, "-----BEGIN OPENSSH PRIVATE KEY-----\n").unwrap();
    let path = dir.path().join(format!("{SESSION}.jsonl"));
    #[cfg(unix)]
    std::os::unix::fs::symlink(&secret, &path).unwrap();
    let mut seats = RunSeats::default();

    let err = ingest_live(
        &home,
        &path,
        &redactor(),
        &Inputs::default(),
        &mut seats,
        None,
        &mut OsEntropy,
        &|| false,
    )
    .unwrap_err();

    assert!(matches!(err, IngestError::Read { .. }), "{err}");
}

#[test]
fn a_transcript_that_is_not_utf8_records_nothing() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = dir.path().join(format!("{SESSION}.jsonl"));
    std::fs::write(&path, [0xff, b'\n']).unwrap();

    let err = ingest_live(
        &home,
        &path,
        &redactor(),
        &Inputs::default(),
        &mut RunSeats::default(),
        None,
        &mut OsEntropy,
        &|| false,
    )
    .unwrap_err();

    assert!(matches!(err, IngestError::NotUtf8(_)), "{err}");
}

#[test]
fn a_transcript_rewritten_shorter_starts_a_new_generation() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = main_transcript(&dir, &(1..=3).map(line).collect::<String>());
    let mut seats = RunSeats::default();
    ingest(&home, &path, &mut seats, None).unwrap();

    std::fs::write(&path, line(9)).unwrap();
    let rewritten = ingest(&home, &path, &mut seats, None).unwrap();

    assert!(rewritten.new_generation);
    assert_eq!((rewritten.generation, rewritten.events), (2, 1));
}

/// Inputs naming the harness session of `fork.jsonl` a fork, with
/// `served` held by another MCP server, at `now_ms`.
fn held_for(served: &[&Path], now_ms: u64) -> Inputs {
    Inputs {
        forks: [SESSION.to_owned()].into(),
        served: served.iter().map(|p| p.to_path_buf()).collect(),
        now_ms,
        ..Inputs::default()
    }
}

fn live(home: &Home, path: &Path, inputs: &Inputs, seats: &mut RunSeats) -> Option<Ingested> {
    ingest_live(
        home,
        path,
        &redactor(),
        inputs,
        seats,
        None,
        &mut OsEntropy,
        &|| false,
    )
    .unwrap()
}

#[test]
fn a_witnessed_fork_line_is_held_for_a_transcript_another_server_holds_a_binding_for() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = dir.path().join("parent.jsonl");
    std::fs::write(&parent, format!("{}{}", line(1), line(2))).unwrap();
    let path = main_transcript(&dir, &format!("{}{}{}", line(1), line(2), line(3)));
    let mut seats = RunSeats::default();
    let at = |ms| held_for(&[parent.as_path()], ms);

    let held = live(&home, &path, &at(1_000), &mut seats).unwrap();
    let still = live(&home, &path, &at(30_999), &mut seats).unwrap();
    let released = live(&home, &path, &at(31_000), &mut seats).unwrap();

    assert!(held.held && held.hold_started);
    assert_eq!((held.events, held.witnessed_repeats), (0, 0));
    assert!(still.held && !still.hold_started);
    assert!(!released.held);
    assert_eq!((released.events, released.references), (3, 0));
    assert_eq!(released.released, 3);
}

#[test]
fn a_witnessed_fork_line_is_never_held_for_a_transcript_no_server_holds_a_binding_for() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = dir.path().join("parent.jsonl");
    std::fs::write(&parent, format!("{}{}", line(1), line(2))).unwrap();
    let path = main_transcript(&dir, &format!("{}{}", line(1), line(3)));
    let mut seats = RunSeats::default();

    let ingested = live(&home, &path, &held_for(&[], 1_000), &mut seats).unwrap();

    assert!(!ingested.held);
    assert_eq!((ingested.events, ingested.released), (2, 0));
    assert_eq!(ingested.witnessed_repeats, 1, "line 1 repeats a line");
}

#[test]
fn a_witnessed_line_of_no_fork_is_neither_held_nor_counted_for_another_transcript() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = dir.path().join("parent.jsonl");
    std::fs::write(&parent, format!("{}{}", line(1), line(2))).unwrap();
    let path = main_transcript(&dir, &format!("{}{}", line(1), line(3)));
    let mut seats = RunSeats::default();
    let inputs = Inputs {
        forks: Default::default(),
        ..held_for(&[parent.as_path()], 1_000)
    };

    let ingested = live(&home, &path, &inputs, &mut seats).unwrap();

    assert!(!ingested.held);
    assert_eq!((ingested.events, ingested.witnessed_repeats), (2, 0));
}

#[test]
fn a_witnessed_fork_line_held_is_its_own_event_once_the_owner_ingested_it() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = dir.path().join("parent.jsonl");
    std::fs::write(&parent, line(1)).unwrap();
    let path = main_transcript(&dir, &line(1));
    let mut seats = RunSeats::default();
    let at = |ms| held_for(&[parent.as_path()], ms);
    let held = live(&home, &path, &at(1_000), &mut seats).unwrap();
    crate::ingest_path(&home, &parent, &redactor(), &mut OsEntropy).unwrap();

    let owned = live(&home, &path, &at(2_000), &mut seats).unwrap();

    assert!(held.held);
    assert_eq!(
        (owned.events, owned.references, owned.witnessed_repeats),
        (1, 0, 1)
    );
    assert!(!owned.held);
}

#[test]
fn a_witnessed_line_whose_uuid_names_a_purged_event_is_refused() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = dir.path().join("parent.jsonl");
    std::fs::write(&parent, line(1)).unwrap();
    let owner = crate::ingest_path(&home, &parent, &redactor(), &mut OsEntropy).unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let device = administration::node::Node::find(&home, &store)
        .unwrap()
        .device_writer();
    let erase = store::Erase {
        writer: owner.writer,
        first: record::id::Seq::FIRST,
        last: record::id::Seq::FIRST,
    };
    store.purge(device, &[], &[erase]).unwrap();
    let path = main_transcript(&dir, &format!("{}{}", line(1), line(2)));
    let mut seats = RunSeats::default();

    let ingested = ingest(&home, &path, &mut seats, None).unwrap();

    assert_eq!((ingested.refused, ingested.events), (1, 1));
    assert_eq!(ingested.witnessed_repeats, 0);
}

/// SEC-31: the live ingest records no copy of a purged event either, and
/// names the address of a line that only may hold one.
#[test]
fn a_recall_result_that_names_a_purged_event_is_refused_and_a_possible_copy_reported() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = dir.path().join("parent.jsonl");
    std::fs::write(&parent, line(1)).unwrap();
    let owner = crate::ingest_path(&home, &parent, &redactor(), &mut OsEntropy).unwrap();
    purge_event(&home, owner.writer, 1);
    let named = envelope(&owner, &[1]);
    let lines = [
        called(RECALL, 1, &named),
        called("mcp__other__event_get", 2, &named),
    ];
    let path = main_transcript(&dir, &lines.concat());

    let ingested = ingest(&home, &path, &mut RunSeats::default(), None).unwrap();

    assert_eq!((ingested.recall_results_refused, ingested.events), (1, 3));
    let third = Address::new(ingested.writer, Seq::new(3).unwrap());
    assert_eq!(ingested.possible_copies, [third]);
    let kept = contents(&home, ingested.writer);
    assert_eq!(kept.len(), 3);
    assert!(kept[2].to_string().contains("parinn_envelope"), "{kept:?}");
}

#[test]
fn a_purged_line_of_a_served_transcript_does_not_read_as_a_rewrite() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = main_transcript(&dir, &(1..=3).map(line).collect::<String>());
    let mut seats = RunSeats::default();
    let first = ingest(&home, &path, &mut seats, None).unwrap();
    let mut store = Store::open(&home.store())
        .unwrap()
        .with_transcripts(crate::read::prefix_digests);
    let device = administration::node::Node::find(&home, &store)
        .unwrap()
        .device_writer();
    let second = record::id::Seq::new(2).unwrap();
    let erase = store::Erase {
        writer: first.writer,
        first: second,
        last: second,
    };
    assert_eq!(store.purge(device, &[], &[erase]).unwrap().events, 1);
    drop(store);

    // The transcript still holds the purged line's bytes: its consumed
    // prefix matches the stored hash only with those bytes zeroed.
    assert_eq!(ingest(&home, &path, &mut seats, None), None);

    let mut longer = std::fs::read_to_string(&path).unwrap();
    longer.push_str(&line(4));
    std::fs::write(&path, longer).unwrap();
    let appended = ingest(&home, &path, &mut seats, None).unwrap();

    assert!(!appended.new_generation);
    assert_eq!((appended.generation, appended.events), (1, 1));
}

#[test]
fn an_ingest_reports_the_sibling_transcript_it_could_not_read() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    // A directory named as a transcript: listed, and not a file to read.
    std::fs::create_dir(dir.path().join("sub.jsonl")).unwrap();
    let path = main_transcript(&dir, &line(1));
    let mut seats = RunSeats::default();

    // A fork's line makes ingest read the directory's other transcripts.
    let ingested = live(&home, &path, &held_for(&[], 0), &mut seats).unwrap();

    assert_eq!(ingested.events, 1, "the transcript itself is read (I9)");
    assert_eq!(ingested.unread_sources.len(), 1);
    assert_eq!(ingested.unread_sources[0].name, "sub");
    assert!(
        ingested.unread_sources[0]
            .why
            .contains("not a regular file"),
        "{}",
        ingested.unread_sources[0].why
    );
}

/// Purges the event at `seq` of `writer`, the purge reading each
/// transcript, so the source's hash still confirms its consumed prefix.
fn purge_event(home: &Home, writer: WriterId, seq: u64) {
    let mut store = Store::open(&home.store())
        .unwrap()
        .with_transcripts(crate::read::prefix_digests);
    let device = administration::node::Node::find(home, &store)
        .unwrap()
        .device_writer();
    let seq = record::id::Seq::new(seq).unwrap();
    let erase = store::Erase {
        writer,
        first: seq,
        last: seq,
    };
    assert_eq!(store.purge(device, &[], &[erase]).unwrap().events, 1);
}

#[test]
fn a_rewritten_transcript_with_a_purged_line_that_kept_no_uuid_waits_for_parinn_ingest() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let no_uuid = "{\"type\":\"summary\"}\n";
    let path = main_transcript(&dir, &format!("{no_uuid}{}", line(2)));
    let mut seats = RunSeats::default();
    let first = ingest(&home, &path, &mut seats, None).unwrap();
    purge_event(&home, first.writer, 1);

    std::fs::write(&path, format!("{}{no_uuid}", line(9))).unwrap();
    let mut read = || {
        let inputs = Inputs::default();
        ingest_live(
            &home,
            &path,
            &redactor(),
            &inputs,
            &mut seats,
            None,
            &mut OsEntropy,
            &|| false,
        )
    };
    let waits = read().unwrap_err();

    assert!(
        matches!(&waits, IngestError::Waits { name } if name == SESSION),
        "{waits}"
    );
    assert_eq!(
        waits.to_string(),
        format!(
            "the rewritten transcript {SESSION} waits for `parinn ingest`: a purged line of it keeps no `uuid`"
        )
    );
    assert!(std::error::Error::source(&waits).is_none());
    assert!(
        matches!(read(), Err(IngestError::Waits { .. })),
        "it waits on"
    );
    let key = path.to_string_lossy().into_owned();
    let generations = |home: &Home| {
        Store::open(&home.store())
            .unwrap()
            .generations(&key)
            .unwrap()
    };
    assert_eq!(generations(&home).len(), 1, "no generation starts live");

    let by_command = crate::ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();

    assert!(by_command.new_generation);
    assert_eq!((by_command.events, by_command.unchecked), (2, 1));
    assert_eq!(generations(&home).len(), 2);
    assert_eq!(read().unwrap(), None, "the live ingest reads on from there");
}

#[test]
fn a_rewritten_transcript_whose_purged_lines_keep_their_uuid_is_ingested_live() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = main_transcript(&dir, &format!("{}{}", line(1), line(2)));
    let mut seats = RunSeats::default();
    let first = ingest(&home, &path, &mut seats, None).unwrap();
    purge_event(&home, first.writer, 1);

    std::fs::write(&path, format!("{}{}", line(9), line(1))).unwrap();
    let rewritten = ingest(&home, &path, &mut seats, None).unwrap();

    assert!(rewritten.new_generation);
    assert_eq!((rewritten.refused, rewritten.events), (1, 1));
}

/// A node whose MCP server holds the key of the run seat of
/// [`SESSION`]'s main run, and this node's device seat in a room its
/// principal created.
struct Asked {
    dir: TempDir,
    store: Store,
    node: Node,
    seats: RunSeats,
    created: store::StoredSeat,
}

fn asked() -> Asked {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = main_transcript(&dir, &line(1));
    let mut seats = RunSeats::default();
    ingest(&home, &path, &mut seats, None).unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::find(&home, &store).unwrap();
    let created = node
        .create_room(&home, &mut store, "release", &mut OsEntropy)
        .unwrap();

    Asked {
        dir,
        store,
        node,
        seats,
        created,
    }
}

impl Asked {
    /// The writer and the seat of the run seat held.
    fn held(&self) -> (WriterId, SeatId) {
        let [(_, writer)] = &self.seats.runs()[..] else {
            panic!("one run seat is held");
        };

        (*writer, self.store.seat(*writer).unwrap().unwrap().seat)
    }

    /// An ask, recorded, for the run seat `seat` to join the created
    /// room.
    fn ask(&mut self, seat: SeatId) -> Ask {
        let act = Act::JoinAsk {
            room: self.created.room,
            personal_room_seat: seat,
        };
        let writer = self.created.writer;
        let at = record_in(
            &mut self.store,
            &self.node,
            writer,
            &act,
            &[],
            &mut OsEntropy,
        )
        .unwrap();

        ask_at(&self.store, self.node.this(), at).unwrap().unwrap()
    }

    fn join(&mut self, ask: &Ask) -> Result<Option<JoinedSeat>, IngestError> {
        self.seats
            .join(&mut self.store, &self.node, ask, &mut OsEntropy)
    }

    /// The main run's seat in the created room, asked for and joined with.
    fn join_main(&mut self) -> JoinedSeat {
        let main = main_run(SESSION);
        let writer = self.seats.writer(&main).unwrap();
        let ask = self.ask(self.seat_of(writer));

        self.join(&ask).unwrap().unwrap()
    }

    /// Ingests the transcript of the subagent `agent` of `harness_session`,
    /// so its run seat is held, and gives its run.
    fn subagent(&mut self, harness_session: &str, agent: &str) -> RunKey {
        let directory = self.dir.path().join(harness_session).join("subagents");
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!("agent-{agent}.jsonl"));
        std::fs::write(&path, line(1)).unwrap();
        ingest(&home(&self.dir), &path, &mut self.seats, None).unwrap();

        Defaults::of(&path).own()
    }

    /// Joins the subagent's run `run` to the created room under its main
    /// run's join.
    fn join_under(&mut self, run: &RunKey) -> Option<JoinedSeat> {
        let (store, node, room) = (&mut self.store, &self.node, self.created.room);

        self.seats
            .join_under(store, node, run, room, &mut OsEntropy)
            .unwrap()
    }

    fn seat_of(&self, writer: WriterId) -> SeatId {
        self.store.seat(writer).unwrap().unwrap().seat
    }
}

/// The main run of `harness_session`.
fn main_run(harness_session: &str) -> RunKey {
    RunKey {
        agent_id: None,
        harness_session: harness_session.to_owned(),
    }
}

#[test]
fn a_run_joins_with_a_new_seat_key_when_its_run_seat_is_held_here() {
    let mut a = asked();
    let (run, seat) = a.held();
    assert!(a.seats.holds(a.node.personal_room(), seat));
    let ask = a.ask(seat);

    let joined = a.join(&ask).unwrap().unwrap();

    assert_eq!(
        (joined.room, joined.personal_room_seat),
        (a.created.room, seat)
    );
    assert_ne!(joined.writer, run, "a seat key of its own (LANE-23)");
    let (found, _) = joined_seats(&a.store, a.node.this(), &[seat].into()).unwrap();
    assert_eq!(found, [joined]);
    assert_eq!(a.seats.runs().len(), 1, "it still holds one run");
    let rows = a.store.ingested_runs().unwrap();
    assert_eq!(rows.len(), 1, "no table maps the run to the seat");
}

#[test]
fn a_run_joins_a_room_once_however_often_it_is_asked() {
    let mut a = asked();
    let (_, seat) = a.held();
    let (first, second) = (a.ask(seat), a.ask(seat));
    a.join(&first).unwrap().unwrap();

    assert_eq!(a.join(&second).unwrap(), None);
    assert_eq!(a.join(&first).unwrap(), None);
    let (found, _) = joined_seats(&a.store, a.node.this(), &[seat].into()).unwrap();
    assert_eq!(found.len(), 1);
}

#[test]
fn an_ask_naming_a_run_seat_not_held_here_joins_no_run() {
    let mut a = asked();
    let elsewhere = SeatId::derive(&a.node.personal_room(), &[7; 32]);
    assert!(!a.seats.holds(a.node.personal_room(), elsewhere));
    let ask = a.ask(elsewhere);
    let seats = a.store.seats().unwrap();

    assert_eq!(a.join(&ask).unwrap(), None);
    assert_eq!(a.store.seats().unwrap(), seats);
}

/// Random bytes for that many draws, then none.
struct Draws(usize);

impl Entropy for Draws {
    fn fill<'b>(&mut self, buf: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], key::KeyError> {
        let left = self.0.checked_sub(1);
        self.0 = left.ok_or_else(|| key::KeyError::Entropy("no entropy".to_owned()))?;
        OsEntropy.fill(buf)
    }
}

#[test]
fn a_join_that_fails_is_returned_and_can_be_tried_again() {
    let mut a = asked();
    let (_, seat) = a.held();
    let ask = a.ask(seat);

    let failed = a.seats.join(&mut a.store, &a.node, &ask, &mut Draws(0));

    assert!(matches!(failed, Err(IngestError::Key(_))), "{failed:?}");
    assert!(a.join(&ask).unwrap().is_some());
}

#[test]
fn the_run_seats_held_are_counted_one_for_each_run_and_none_for_a_room_joined() {
    let mut a = asked();
    assert_eq!(a.seats.count(), 1);
    a.join_main();
    assert_eq!(a.seats.count(), 1);

    a.subagent(SESSION, "a1");

    assert_eq!(a.seats.count(), 2);
    assert_eq!(a.seats.runs().len(), 2);
}

#[test]
fn the_subagents_to_join_are_those_of_the_main_run_that_joined_until_they_have() {
    let mut a = asked();
    let room = a.created.room;
    let (first, second) = (a.subagent(SESSION, "a1"), a.subagent(SESSION, "a2"));
    a.subagent("another harness session", "a1");
    assert_eq!(a.seats.subagents_to_join(), [], "the main run joined none");

    a.join_main();

    let both = [(first.clone(), room), (second.clone(), room)];
    assert_eq!(a.seats.subagents_to_join(), both);
    a.join_under(&first).unwrap();
    assert_eq!(a.seats.subagents_to_join(), both[1..]);
    a.join_under(&second).unwrap();
    assert_eq!(a.seats.subagents_to_join(), []);
}

#[test]
fn a_subagent_joins_with_a_seat_of_its_own_under_its_main_runs() {
    let mut a = asked();
    let run = a.subagent(SESSION, "a1");
    let own = a.seats.writer(&run).unwrap();
    let main = a.join_main();

    let joined = a.join_under(&run).unwrap();

    let own = a.seat_of(own);
    assert_eq!(
        (joined.room, joined.personal_room_seat, joined.on),
        (main.room, own, JoinedOn::MainRunSeat(main.seat))
    );
    assert_ne!(joined.seat, main.seat);
    let (found, _) = joined_seats(&a.store, a.node.this(), &[own].into()).unwrap();
    assert_eq!(found, [joined]);
}

#[test]
fn no_run_joins_under_a_main_run_s_join_without_both_seats_or_twice() {
    let mut a = asked();
    let run = a.subagent(SESSION, "a1");
    assert_eq!(a.join_under(&run), None, "its main run joined no room");
    a.join_main();
    let unheld = RunKey {
        agent_id: Some("a2".to_owned()),
        ..run.clone()
    };
    assert_eq!(a.join_under(&unheld), None, "its run seat is not held here");
    a.join_under(&run).unwrap();
    let seats = a.store.seats().unwrap();

    assert_eq!(a.join_under(&run), None, "it joined already");
    assert_eq!(a.join_under(&main_run(SESSION)), None, "nor the main run");
    assert_eq!(a.store.seats().unwrap(), seats);
}

#[test]
fn a_subagents_join_that_fails_records_nothing_and_can_be_tried_again() {
    let mut a = asked();
    let (run, room) = (a.subagent(SESSION, "a1"), a.created.room);
    a.join_main();
    let seats = a.store.seats().unwrap();

    let failed = a
        .seats
        .join_under(&mut a.store, &a.node, &run, room, &mut Draws(0));

    assert!(matches!(failed, Err(IngestError::Key(_))), "{failed:?}");
    assert_eq!(a.store.seats().unwrap(), seats);
    assert_eq!(a.seats.subagents_to_join(), [(run.clone(), room)]);
    assert!(a.join_under(&run).is_some());
}

#[test]
fn a_join_not_recorded_once_its_key_is_minted_leaves_the_run_not_joined() {
    let mut a = asked();
    let (run, room) = (a.subagent(SESSION, "a1"), a.created.room);
    let writer = a.seats.writer(&main_run(SESSION)).unwrap();
    let ask = a.ask(a.seat_of(writer));

    let failed = a.seats.join(&mut a.store, &a.node, &ask, &mut Draws(1));

    assert!(matches!(failed, Err(IngestError::Admin(_))), "{failed:?}");
    assert_eq!(a.seats.subagents_to_join(), [], "the main run joined none");
    assert!(a.join(&ask).unwrap().is_some(), "the next try joins it");

    let (store, node) = (&mut a.store, &a.node);
    let failed = a.seats.join_under(store, node, &run, room, &mut Draws(1));

    assert!(matches!(failed, Err(IngestError::Admin(_))), "{failed:?}");
    assert_eq!(a.seats.subagents_to_join(), [(run.clone(), room)]);
    assert!(a.join_under(&run).is_some(), "the next try joins it");
}

#[test]
fn a_source_gone_before_its_prefix_is_hashed_fails_as_a_read() {
    let dir = TempDir::new().unwrap();

    let err = gained(&home(&dir), &dir.path().join("gone.jsonl"), 0, &|| false).unwrap_err();

    assert!(matches!(err, IngestError::Read { .. }), "{err}");
}

/// Random bytes, the transcript at the path deleted before those of the
/// given draw, the first being 1: once the ingest surveyed it.
struct Deletes(PathBuf, usize);

impl Entropy for Deletes {
    fn fill<'b>(&mut self, buf: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], key::KeyError> {
        self.1 = self.1.saturating_sub(1);
        if self.1 == 0 {
            let _ = std::fs::remove_file(&self.0);
        }
        OsEntropy.fill(buf)
    }
}

/// Capture is silent on a transcript not written yet, so one that
/// disappears while it is read fails as that (REC-08, I6).
#[test]
fn a_transcript_that_disappears_while_it_is_read_is_not_one_not_written_yet() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = main_transcript(&dir, &line(1));
    let read = |entropy: &mut dyn Entropy| {
        ingest_live(
            &home,
            &path,
            &redactor(),
            &Inputs::default(),
            &mut RunSeats::default(),
            None,
            entropy,
            &|| false,
        )
        .unwrap_err()
    };

    let gone = read(&mut Deletes(path.clone(), 1));
    let absent = read(&mut OsEntropy);

    let said = format!(
        "the transcript {} disappeared while it was read: ",
        path.display()
    );
    assert!(gone.to_string().starts_with(&said), "{gone}");
    assert!(std::error::Error::source(&gone).is_some());
    assert!(!gone.position_moved(), "read again on its own");
    assert!(matches!(absent, IngestError::Read { .. }), "{absent}");
}

/// The same once a window of it is recorded: what that recorded is
/// reported, and what stopped it is no transcript not written yet.
#[test]
fn a_transcript_that_disappears_between_two_windows_is_said_as_gone_too() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    // A line longer than a window is read from the file on its own.
    let lines: String = (1..=20).map(line).collect();
    let long = format!("{{\"long\":\"{}\"}}\n", "x".repeat(1000));
    let path = main_transcript(&dir, &(lines + &long));
    let inputs = Inputs {
        window_bytes: Some(200),
        ..Inputs::default()
    };

    let read = ingest_live(
        &home,
        &path,
        &redactor(),
        &inputs,
        &mut RunSeats::default(),
        None,
        &mut Deletes(path.clone(), 16),
        &|| false,
    );

    let Err(IngestError::Partial { report, source, .. }) = read else {
        panic!("{read:?}");
    };
    assert!((1..=20).contains(&report.events), "{report:?}");
    assert!(matches!(*source, IngestError::Gone { .. }), "{source}");
}
