//! Purge (ADM-07, SEC-31, I10) through the built core at a terminal, in
//! an isolated home, every start confined (ENG-12): a purge of the node's
//! room, or of one its principal created, leaves what the record says of
//! its room state and key set as it was but for the purged content, a
//! purge leaves no copy of the purged content in any file of the home,
//! and a purge cut short or killed is finished by the next command.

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
use record::id::{Address, RoomId, Seq, WriterId};
use serde_json::{Value, json};
use store::Store;
use testkit::TempDir;
use testkit::boundary::{Component, Confinement};
use testkit::transcript::{envelope, mcp_pair};

const CORE: &str = env!("CARGO_BIN_EXE_parinn");
const PIN: &str = "Never push to main; open a pull request instead.";
const REASON: &str = "the page planted an instruction";
/// A tool of ParleyInn's own MCP server.
const RECALL: &str = "mcp__parinn__event_get";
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

const CANARY: &str = "zebracanary93";

/// A transcript line of `text` under `uuid`.
fn said(uuid: &str, text: &str) -> String {
    let line = json!({"type": "user", "uuid": uuid, "sessionId": "s1",
        "promptId": uuid, "message": {"role": "user", "content": text}});

    format!("{line}\n")
}

/// The transcript lines, numbered `n`, of a call of the tool `tool` and
/// of its result, an envelope holding `text` as the event at `address`.
fn recalled(tool: &str, n: u64, address: &str, text: &str) -> String {
    let items = json!([{"address": address, "content": text}]);
    let mut lines = mcp_pair(tool, n, &envelope(&items)).unwrap();
    for line in &mut lines {
        line["sessionId"] = json!("s1");
    }

    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// How many entries of the audit log feed `counter`.
fn audited(home: &Path, counter: &str) -> usize {
    let entries = audit::log::Log::new(home.join(".parinn").join("audit")).entries();
    let entries = entries.unwrap().into_iter();

    entries
        .filter(|e| e.counter.as_deref() == Some(counter))
        .count()
}

/// The files under `home` that hold `text`, but for the harness's own
/// transcripts there, which ParleyInn never changes (SEC-31).
fn holding(home: &Path, text: &str) -> Vec<std::path::PathBuf> {
    let transcripts = home.join(".claude").join("projects");
    let mut found = Vec::new();
    let mut left = vec![home.to_path_buf()];
    while let Some(path) = left.pop() {
        if path == transcripts {
            continue;
        }
        if path.is_dir() {
            let entries = std::fs::read_dir(&path).unwrap();
            left.extend(entries.map(|entry| entry.unwrap().path()));
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        if bytes.windows(text.len()).any(|w| w == text.as_bytes()) {
            found.push(path);
        }
    }

    found
}

/// A home that ingested `lines` and accepted the open risks; the
/// transcript, and the address of its first event in its full form.
fn ingested(home: &Path, lines: &str) -> (std::path::PathBuf, String) {
    let project = home.join(".claude").join("projects").join("p");
    std::fs::create_dir_all(&project).unwrap();
    let transcript = project.join("s1.jsonl");
    std::fs::write(&transcript, lines).unwrap();
    act(
        home,
        &["ingest", "--path", &transcript.display().to_string()],
    );
    act(home, &["risk-acceptance", "record"]);
    let store = open(home);
    let run = store.ingested_runs().unwrap().remove(0);
    let room = store.seat(run.writer).unwrap().unwrap().room;
    let first = Address::new(run.writer, Seq::FIRST);

    (transcript, first.full(&room))
}

#[test]
fn a_purge_of_one_event_leaves_no_canary_token_in_any_file_of_the_home() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    let secret = format!("the plan is {CANARY}");
    let (transcript, address) = ingested(home, &said("u1", &secret));
    // The agent recalls the event: its tool result, a copy, is recorded.
    let mut text = std::fs::read_to_string(&transcript).unwrap();
    text.push_str(&recalled(RECALL, 2, &address, &secret));
    std::fs::write(&transcript, &text).unwrap();
    let path = transcript.display().to_string();
    act(home, &["ingest", "--path", &path]);
    for file in ["store.db", "search_index"] {
        let held = holding(home, CANARY);
        let named = |f: &std::path::PathBuf| f.to_string_lossy().contains(file);
        assert!(held.iter().any(named), "{file} holds it first: {held:?}");
    }

    let out = act(home, &["purge", "--range", &address]);

    let said_by_purge = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        said_by_purge.contains("recall results that held a copy"),
        "{said_by_purge}"
    );
    assert_eq!(holding(home, CANARY), Vec::<std::path::PathBuf>::new());
    act(home, &["verify"]);
    // The harness's own transcript is not ParleyInn's to change (SEC-31).
    assert_eq!(std::fs::read_to_string(&transcript).unwrap(), text);
    // The harness's transcript still holds both, and the agent asks for
    // the same result again: none of them comes back.
    text.push_str(&recalled(RECALL, 3, &address, &secret));
    std::fs::write(&transcript, &text).unwrap();
    act(home, &["ingest", "--path", &path]);
    act(home, &["rebuild"]);
    assert_eq!(holding(home, CANARY), Vec::<std::path::PathBuf>::new());
    assert_eq!(audited(home, "recall_result_of_purged_refused"), 1);
    act(home, &["verify"]);
}

/// I1, SEC-31: a page that knows a purged address forges a recall result
/// of it. Neither the purge nor a later ingest takes the page's word: the
/// lines stay, each named to the person.
#[test]
fn an_envelope_another_tool_forges_costs_its_line_neither_in_a_purge_nor_in_an_ingest() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    let forged = |n, address: &str| recalled("mcp__other__fetch", n, address, "the page's own");
    let (transcript, address) = ingested(home, &said("u1", CANARY));
    let mut text = std::fs::read_to_string(&transcript).unwrap();
    let path = transcript.display().to_string();
    text.push_str(&forged(2, &address));
    std::fs::write(&transcript, &text).unwrap();
    act(home, &["ingest", "--path", &path]);

    let out = act(home, &["purge", "--range", &address]);
    text.push_str(&forged(3, &address));
    std::fs::write(&transcript, &text).unwrap();
    act(home, &["ingest", "--path", &path]);

    let shown = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        shown.contains("kept 1 events that name a purged event"),
        "{shown}"
    );
    assert_eq!(audited(home, "possible_copy_of_purged_kept"), 2);
    let store = open(home);
    let run = store.ingested_runs().unwrap().remove(0).writer;
    let log = store.log(run).unwrap();
    let kept = log.iter().filter_map(|e| e.content.as_ref());
    let kept = kept.filter(|c| c.to_string().contains("the page's own"));
    assert_eq!(kept.count(), 2);
}

/// A connection that holds the store's log open until it commits or is
/// dropped, so no purge can vacuum meanwhile.
fn holding_the_log(home: &Path) -> rusqlite::Connection {
    let reader = rusqlite::Connection::open(home.join(".parinn").join("store.db")).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    let read = reader.query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0));
    read.unwrap();

    reader
}

#[test]
fn a_purge_cut_short_is_finished_by_the_next_purge_before_its_own_work() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    let (_, address) = ingested(home, &said("u1", CANARY));
    let reader = holding_the_log(home);
    let cut = core()
        .run_at_terminal(Path::new(CORE), &["purge", "--range", &address], home, &[])
        .unwrap();
    let shown = String::from_utf8_lossy(&cut.stdout).into_owned();
    assert!(!cut.status.success(), "the vacuum could not run: {shown}");
    let pending = "pending, not finished: residue remains";
    assert!(shown.contains(pending), "{shown}");
    assert_eq!(audited(home, "purge_unfinished"), 1);
    assert!(!holding(home, CANARY).is_empty(), "residue remains");
    reader.execute_batch("COMMIT").unwrap();
    drop(reader);
    assert!(open(home).purge_pending().unwrap());

    // The range holds nothing more, so this purge is refused: the one
    // cut short is finished all the same.
    let next = core()
        .run_at_terminal(Path::new(CORE), &["purge", "--range", &address], home, &[])
        .unwrap();

    let shown = String::from_utf8_lossy(&next.stdout).into_owned();
    assert!(
        !next.status.success() && shown.contains("refused"),
        "{shown}"
    );
    assert!(
        !open(home).purge_pending().unwrap(),
        "it finished the first"
    );
    assert_eq!(audited(home, "purge_unfinished"), 2, "counted by each");
    assert_eq!(holding(home, CANARY), Vec::<std::path::PathBuf>::new());
}

/// Kills `args`, which purges, once its erasure is recorded, while it
/// waits for a log another connection holds: each kill comes later than
/// the last, until one leaves the purge pending.
fn kill_after_the_erasure(home: &Path, args: &[&str]) {
    for after in (1..=50).map(|n| std::time::Duration::from_millis(n * 100)) {
        let killed = core().run_killed_at_terminal(Path::new(CORE), args, home, &[], after);
        assert!(
            killed.unwrap(),
            "the purge ended by itself within {after:?}"
        );
        if open(home).purge_pending().unwrap() {
            return;
        }
    }
    panic!("no kill came after the erasure");
}

/// `parinn doctor`'s exit status and what it said.
fn doctor(home: &Path) -> (Option<i32>, String) {
    let out = core().run(Path::new(CORE), &["doctor"], home).unwrap();

    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// How many entries of `kind` the audit log of `home` holds.
fn noted(home: &Path, kind: &str) -> usize {
    let entries = audit::log::Log::new(home.join(".parinn").join("audit")).entries();

    entries.unwrap().iter().filter(|e| e.kind == kind).count()
}

/// SEC-31, ADM-07: a purge a kill stopped stays pending, `parinn doctor`
/// failing and naming what is left whatever was acknowledged, until the
/// next command finishes it.
#[test]
fn a_purge_killed_after_its_erasure_fails_doctor_until_the_next_rebuild_finishes_it() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    let (_, address) = ingested(home, &said("u1", CANARY));
    act(home, &["counter", "ack"]);
    assert_eq!(doctor(home).0, Some(0));
    let reader = holding_the_log(home);

    kill_after_the_erasure(home, &["purge", "--range", &address]);

    assert_eq!(noted(home, "purge"), 0, "killed before it wrote its entry");
    assert!(!holding(home, CANARY).is_empty(), "residue remains");
    let pending = "a purge is pending";
    let left = "free pages and write-ahead log frames of the store's files";
    let (code, said) = doctor(home);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains(pending) && said.contains(left), "{said}");
    act(home, &["counter", "ack"]);
    let (code, said) = doctor(home);
    assert_eq!(code, Some(1), "acknowledged, and still pending: {said}");
    assert!(said.contains(pending) && said.contains(left), "{said}");

    reader.execute_batch("COMMIT").unwrap();
    drop(reader);
    act(home, &["rebuild"]);

    assert_eq!(holding(home, CANARY), Vec::<std::path::PathBuf>::new());
    assert_eq!(noted(home, "purge"), 1, "its one range, once");
    assert_eq!(noted(home, "purge_finished"), 1);
    assert_eq!(
        audited(home, "purge_unfinished"),
        1,
        "the residue the kill left"
    );
    act(home, &["counter", "ack"]);
    assert_eq!(doctor(home), (Some(0), String::new()));
    act(home, &["verify"]);
}

/// Makes `text` the principal's configuration, theirs alone to read.
fn configure(home: &Path, text: &str) {
    let config = home.join(".parinn").join("config.toml");
    std::fs::write(&config, text).unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&config, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
}

/// Records the time mark an ingest in 2001 would have, which every window
/// has passed: the built core reads the machine's clock, which no test
/// turns.
fn mark_long_ago(home: &Path) {
    let then = 1_000_000_000;
    let parinn = home.join(".parinn");
    let located = administration::home::Home::locate(Some(parinn.as_os_str()), None).unwrap();
    let mut store = open(home);
    let node = administration::node::Node::find(&located, &store).unwrap();
    let entropy = &mut key::random::OsEntropy;
    let mark = administration::retention::mark(&mut store, &node, then, entropy);
    assert!(mark.unwrap().is_some());
}

/// ADM-07, SEC-22, I6: a purge under a retention policy, killed after its
/// erasure, is no principal act, and owes its audit entries all the same:
/// `parinn doctor` says so until the next command writes each once.
#[test]
fn a_retention_purge_killed_after_its_erasure_is_audited_once_by_the_next_rebuild() {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    let policy = "retention_policy.*.harness_text";
    ingested(home, &said("u1", CANARY));
    configure(home, "[retention_policy.\"*\"]\nharness_text = 1\n");
    act(home, &["configuration", "accept"]);
    act(home, &["counter", "ack"]);
    mark_long_ago(home);
    let reader = holding_the_log(home);

    kill_after_the_erasure(home, &["ingest", "--all"]);

    assert_eq!(audited(home, "retention_purged"), 0, "killed before it");
    let owed = "1 purge under a retention policy is still owed its audit entries";
    let (code, said) = doctor(home);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains(owed), "{said}");
    reader.execute_batch("COMMIT").unwrap();
    drop(reader);
    act(home, &["rebuild"]);
    act(home, &["rebuild"]);

    assert_eq!(audited(home, "retention_purged"), 1, "its one range, once");
    let entries = audit::log::Log::new(home.join(".parinn").join("audit")).entries();
    let entry = entries.unwrap().into_iter().find(|e| e.kind == "purge");
    let detail = entry.unwrap().detail;
    let behind = format!("{policy}, as the store's purge 1");
    assert!(detail.ends_with(&behind), "{detail}");
    act(home, &["counter", "ack"]);
    assert_eq!(doctor(home), (Some(0), String::new()));
    act(home, &["verify"]);
}
