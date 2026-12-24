//! A room purge (ADM-07, I10): the built core purges the node's room, or
//! one its principal created, at a terminal, and what the record says of
//! its room state and its key set is what it said before, but for the
//! purged content, in an isolated home, every start confined (ENG-12).

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]
#![allow(
    clippy::panic,
    reason = "a start the confinement refuses fails the test with its message"
)]

use std::path::Path;
use std::process::Output;

use record::event::EventKind;
use record::id::{RoomId, WriterId};
use serde_json::{Value, json};
use store::Store;
use testkit::TempDir;
use testkit::boundary::{Component, Confinement};

const CORE: &str = env!("CARGO_BIN_EXE_parinn");
const PIN: &str = "Never push to main; open a pull request instead.";
const REASON: &str = "the page planted an instruction";
const TITLE: &str = "Kestrel, the spring billing move";

fn core() -> Confinement {
    Confinement::of(Component::Core).unwrap_or_else(|e| panic!("{e}"))
}

/// Runs `parinn args` at a terminal, as the person does.
#[track_caller]
fn act(home: &Path, args: &[&str]) -> Output {
    let out = core()
        .run_at_terminal(Path::new(CORE), args, home, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    out
}

fn open(home: &Path) -> Store {
    Store::open(&home.join(".parinn").join("store.db")).unwrap()
}

/// What the record says of the node's room state and key set: each
/// seat, and each event of a key set kind with its content.
fn state(home: &Path) -> (Vec<(WriterId, RoomId, String)>, Vec<String>) {
    let store = open(home);
    let seats = store.seats().unwrap();
    let keys = seats
        .iter()
        .flat_map(|s| store.log(s.writer).unwrap())
        .filter(|e| {
            matches!(
                e.link.header.kind,
                EventKind::KeyEvent | EventKind::CreateRoom | EventKind::CertificateRecord
            )
        })
        .map(|e| {
            let content = e.content.map(|c| c.to_string()).unwrap_or_default();
            format!("{} {content}", e.link.header.address)
        })
        .collect();
    let seats = seats
        .into_iter()
        .map(|s| (s.writer, s.room, s.seat.to_string()))
        .collect();

    (seats, keys)
}

/// What each event of every writer still holds.
fn contents(home: &Path) -> Vec<String> {
    let store = open(home);

    store
        .seats()
        .unwrap()
        .iter()
        .flat_map(|s| store.log(s.writer).unwrap())
        .filter_map(|e| e.content)
        .map(|c| c.to_string())
        .collect()
}

/// The create room acts `parinn verify` shows void in a record that
/// verifies.
fn void_create_room_acts(home: &Path) -> Value {
    let out = act(home, &["verify", "--json"]);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();

    report["void_create_room_acts"].clone()
}

/// The quarantines in force, without the principal's words.
fn quarantines(home: &Path) -> Vec<Value> {
    let out = act(home, &["quarantine", "list", "--json"]);
    let listed: Value = serde_json::from_slice(&out.stdout).unwrap();
    let entries = listed["quarantines"].as_array().unwrap().clone();

    entries
        .into_iter()
        .map(|mut e| {
            e.as_object_mut().unwrap().remove("reason");
            e
        })
        .collect()
}

#[test]
fn a_room_purge_leaves_room_state_and_the_key_set_as_they_were() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    act(home, &["risk-acceptance", "record"]);
    act(home, &["pin", "add", "--type", "constraint", PIN]);
    let room = open(home).seats().unwrap()[0].room;
    act(
        home,
        &[
            "quarantine",
            "add",
            "--room",
            &room.to_string(),
            "--reason",
            REASON,
        ],
    );
    let (before, listed) = (state(home), quarantines(home));
    assert_eq!(listed.len(), 1);

    act(home, &["purge", "--room", &room.to_string()]);

    assert_eq!(state(home), before);
    assert_eq!(quarantines(home), listed);
    act(home, &["verify"]);
    act(home, &["rebuild"]);
    act(home, &["verify"]);
    assert_eq!(state(home), before);
    for text in contents(home) {
        assert!(!text.contains(PIN) && !text.contains(REASON), "{text}");
    }
}

/// ADM-07, LANE-35: a room's title is the principal's text, so a purge of
/// the room takes it as it takes the room's pins, and the room id still
/// derives.
#[test]
fn a_purge_of_a_created_room_takes_its_title_and_its_room_id_still_derives() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    let created = act(home, &["room", "create", TITLE]);
    let room = String::from_utf8(created.stdout).unwrap();
    let room = room.trim();
    act(home, &["pin", "add", "--room", room, PIN]);
    for text in [TITLE, PIN] {
        assert!(contents(home).iter().any(|c| c.contains(text)), "{text}");
    }

    act(home, &["purge", "--room", room]);

    assert_eq!(void_create_room_acts(home), json!([]));
    act(home, &["rebuild"]);
    assert_eq!(void_create_room_acts(home), json!([]));
    for text in contents(home) {
        assert!(!text.contains(TITLE) && !text.contains(PIN), "{text}");
    }
}
