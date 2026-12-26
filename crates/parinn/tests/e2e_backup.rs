//! A backup the built core writes (ADM-06, SEC-10, PRV-08): `backup
//! create` succeeds, which it does only once the copy passes verify, and
//! the home's audit log records it; the copy's audit chain verifies, its
//! store holds every event identically with as many payloads, and no file
//! of it holds one of the node's keys, a prompt commitment's included, in
//! an isolated home, every start confined (ENG-12).
//!
//! And the backup restore the built core makes of such a copy (ADM-06,
//! I1): on another node a person recalls every event as they did before
//! the backup, a purge there stands and names the copy (SEC-31), and
//! without `--yes` nothing changes. A home set back to an earlier state
//! takes back neither the later events of its own writers (PRV-09) nor a
//! second event at one seq (PEER-10): each refusal is recorded (REC-21).

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]
#![allow(
    clippy::panic,
    reason = "a start the confinement refuses fails the test with its message"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use audit::log::Log;
use record::event::EventKind;
use record::id::WriterId;
use serde_json::{Value, json};
use store::{Store, Stored};
use testkit::TempDir;
use testkit::boundary::{Component, Confinement};

const CORE: &str = env!("CARGO_BIN_EXE_parinn");

/// The harness session of the prompt.
const SESSION: &str = "686aa14f-b535-45bc-9ed0-5400ea84bec7";

/// A long prompt, so that its content is kept as a payload.
fn long() -> String {
    "rename the module ".repeat(1000)
}

fn core() -> Confinement {
    Confinement::of(Component::Core).unwrap_or_else(|e| panic!("{e}"))
}

/// Runs the core at a terminal, as a person does: its exit code, and what
/// the terminal showed, its line ends as the core wrote them. What the
/// tools around the core say goes to the test's own output.
#[track_caller]
fn ran(home: &Path, args: &[&str]) -> (Option<i32>, String) {
    let out = core()
        .run_at_terminal(Path::new(CORE), args, home, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    let shown = String::from_utf8(out.stdout).unwrap();

    (out.status.code(), shown.replace("\r\n", "\n"))
}

/// [`ran`], which must succeed.
#[track_caller]
fn parinn(home: &Path, args: &[&str]) -> String {
    let (code, shown) = ran(home, args);
    assert_eq!(code, Some(0), "{args:?}: {shown}");

    shown
}

/// Runs the `UserPromptSubmit` hook handler, which keeps a prompt
/// commitment under a key of its own, with a hook budget the development
/// build's seam sets long enough for the confinement's trace.
#[track_caller]
fn submit_prompt(home: &Path, transcript: &Path) {
    let input = json!({
        "session_id": SESSION,
        "transcript_path": transcript,
        "cwd": "/w/my-app",
        "prompt_id": "p1",
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": "continue",
    });
    let out = core()
        .run_in(
            Path::new(CORE),
            &["hook", "UserPromptSubmit"],
            home,
            &[("PARINN_TEST_HOOK_BUDGET_MS", "20000")],
            Some(input.to_string().as_bytes()),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
}

/// Appends the prompt `text` to the transcript at `path`, as the harness
/// does, and ingests it.
#[track_caller]
fn prompt(home: &Path, path: &Path, text: &str) {
    let mut lines = fs::read_to_string(path).unwrap_or_default();
    let line = json!({
        "type": "user",
        "sessionId": SESSION,
        "uuid": testkit::transcript::uuid(lines.lines().count() as u64),
        "message": {"role": "user", "content": text},
    });
    lines.push_str(&format!("{line}\n"));
    fs::write(path, lines).unwrap();
    parinn(home, &["ingest", "--path", path.to_str().unwrap()]);
}

/// A home holding a pin, an ingested prompt and a prompt commitment, and
/// the prompt's transcript.
fn recorded() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    parinn(home, &["pin", "add", "Never push to main."]);
    let transcripts = home.join(".claude/projects/-w-my-app");
    fs::create_dir_all(&transcripts).unwrap();
    let path = transcripts.join(format!("{SESSION}.jsonl"));
    prompt(home, &path, &long());
    submit_prompt(home, &path);

    (dir, path)
}

/// Backs `home` up to a copy in it.
#[track_caller]
fn back_up(home: &Path) -> PathBuf {
    let copy = home.join("copy");
    let said: Value = serde_json::from_str(&parinn(
        home,
        &["backup", "create", copy.to_str().unwrap(), "--json"],
    ))
    .unwrap();
    assert!(said["events"].as_u64().unwrap() > 1, "{said}");

    copy
}

/// A home as [`recorded`] makes it, and a backup of it.
fn backed_up() -> (TempDir, PathBuf) {
    let (dir, _) = recorded();
    let copy = back_up(dir.path());

    (dir, copy)
}

/// Each writer's log.
type Logs = BTreeMap<WriterId, Vec<Stored>>;

/// Every writer's events in the store at `path`.
fn events(path: &Path) -> Logs {
    let store = Store::open_read_only(path).unwrap();
    let writers = store.writers().unwrap().into_iter();

    writers.map(|w| (w, store.log(w).unwrap())).collect()
}

/// Every file below `dir`, by its path within it.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for item in fs::read_dir(next).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let bytes = fs::read(&path).unwrap();
                out.insert(path.strip_prefix(dir).unwrap().to_path_buf(), bytes);
            }
        }
    }

    out
}

#[test]
fn a_backup_holds_every_event_of_the_home_identically_and_its_audit_chain() {
    let (dir, copy) = backed_up();
    let home = dir.path().join(".parinn");

    let mut held = events(&home.join("store.db"));
    let backups: Vec<_> = held
        .values_mut()
        .filter_map(|log| log.pop_if(|e| e.link.header.kind == EventKind::Backup))
        .collect();
    assert_eq!(
        backups.len(),
        1,
        "its own event, recorded once it was written"
    );
    assert_eq!(events(&copy.join("store.db")), held);
    let payloads = files(&copy.join("payloads"));
    assert!(!payloads.is_empty());
    assert_eq!(payloads.len(), files(&home.join("payloads")).len());
    let checked = Log::new(copy.join("audit")).verify().unwrap();
    assert!(checked.entries > 0);
    let entries = Log::new(home.join("audit")).entries().unwrap();
    let started: Vec<&str> = entries.iter().filter_map(|e| e.started_backup()).collect();
    assert_eq!(started, [fs::canonicalize(copy).unwrap().to_str().unwrap()]);
}

/// The key of the home's prompt commitment, as the store keeps it and as
/// bytes.
fn prompt_commitment_key(home: &Path) -> [(PathBuf, Vec<u8>); 2] {
    let store = Store::open_read_only(&home.join(".parinn/store.db")).unwrap();
    let Some(store::PromptState::Held(held)) = store.prompt_commitment(SESSION, "p1").unwrap()
    else {
        panic!("the store holds no key of the prompt commitment");
    };

    [
        (
            "of a prompt commitment, as text".into(),
            held.key.to_hex().into_bytes(),
        ),
        (
            "of a prompt commitment".into(),
            held.key.as_bytes().to_vec(),
        ),
    ]
}

#[test]
fn a_backup_holds_no_key_of_the_node() {
    let (dir, copy) = backed_up();
    let mut keys = files(&dir.path().join(".parinn/keys"));
    assert!(!keys.is_empty(), "this home keeps its keys in files");
    keys.extend(prompt_commitment_key(dir.path()));

    for (path, bytes) in files(&copy) {
        let name = path.to_str().unwrap();
        assert!(
            name == "store.db"
                || name == "search_index"
                || name.starts_with("payloads/")
                || name.starts_with("audit/audit-"),
            "{name}"
        );
        for (key, secret) in &keys {
            assert!(
                !bytes.windows(secret.len()).any(|w| w == secret),
                "{name} holds the key {}",
                key.display()
            );
        }
    }
}

/// A recorded transcript of 115 lines, four of them payloads, with a
/// subagent's result.
const TRANSCRIPT: &str = "testdata/claude-code/2.1.296/transcripts/projects/-w-my-app/205beaae-e4b8-4798-a1aa-cdf50c807136.jsonl";

/// What starts each line of an event's content at a terminal.
const MARGIN: &str = "    ";

/// The store of the home in `home`.
fn store_in(home: &Path) -> PathBuf {
    home.join(".parinn/store.db")
}

/// Carries the copy at `copy` into `home`, as a person brings it to
/// another machine: its path there.
fn carried(copy: &Path, home: &Path) -> String {
    let there = fs::canonicalize(home).unwrap().join("copy");
    fs::rename(copy, &there).unwrap();

    there.to_str().unwrap().to_owned()
}

/// The kinds of the events `home` holds beyond `held`, each of which it
/// must hold identically: its header, content, commitment key and time.
#[track_caller]
fn gained(home: &Path, held: &Logs) -> Vec<EventKind> {
    let mut logs = events(&store_in(home));
    for (writer, log) in held {
        let mut found = logs.remove(writer).unwrap_or_default();
        let more = found.split_off(log.len().min(found.len()));
        assert!(found == *log, "the events of {writer} differ");
        logs.insert(*writer, more);
    }

    logs.into_values()
        .flatten()
        .map(|e| e.link.header.kind)
        .collect()
}

/// The full address range of each writer's log in `home`.
fn ranges(home: &Path) -> Vec<String> {
    let store = Store::open_read_only(&store_in(home)).unwrap();
    let seats = store.seats().unwrap().into_iter();

    seats
        .map(|s| {
            let last = store.log(s.writer).unwrap().len();
            format!("parinn:room/{}/w/{}/1-{last}", s.room, s.writer)
        })
        .collect()
}

/// What a person recalls at a terminal: each event's address, kind and
/// provenance with its content whole, and every origin shown.
#[derive(Debug, Default)]
struct Recalled {
    events: BTreeMap<String, String>,
    origins: BTreeSet<String>,
}

impl Recalled {
    /// Expands `ranges` in `home`, each read cut at the cap continued as
    /// it says.
    #[track_caller]
    fn from(home: &Path, ranges: &[String]) -> Self {
        let mut recalled = Self::default();
        for range in ranges {
            let mut next = Some(range.clone());
            while let Some(words) = next {
                let args = ["event", "expand"].into_iter().chain(words.split(' '));
                let shown = parinn(home, &args.collect::<Vec<_>>());
                next = recalled.read(&shown);
            }
        }

        recalled
    }

    /// Takes in the events of one read, and returns the words that
    /// continue it when it was cut at the cap.
    fn read(&mut self, shown: &str) -> Option<String> {
        for block in shown.trim_end_matches('\n').split("\n\n").skip(1) {
            if let Some(words) = block.strip_prefix("cut at the cap: continue with ") {
                return Some(words.to_owned());
            }
            let (header, content) = block.split_once('\n').unwrap();
            // A provenance names an MCP server as it calls itself, spaces
            // included.
            let (event, derived) = header.rsplit_once(" trust=").unwrap();
            let origin = derived.split(' ').nth(1).unwrap();
            let lines = content.split('\n');
            let lines: Vec<&str> = lines.map(|l| l.strip_prefix(MARGIN).unwrap()).collect();
            let recalled = self.events.entry(event.to_owned()).or_default();
            recalled.push_str(&lines.join("\n"));
            self.origins.insert(origin.to_owned());
        }

        None
    }
}

/// The full address of the long prompt of [`recorded`], its run's first
/// event.
fn long_prompt(home: &Path) -> String {
    let store = Store::open_read_only(&store_in(home)).unwrap();
    let runs = store.ingested_runs().unwrap();
    let writer = runs
        .iter()
        .find(|r| r.run_name() == SESSION)
        .unwrap()
        .writer;
    let room = store.seat(writer).unwrap().unwrap().room;

    format!("parinn:room/{room}/w/{writer}/1")
}

/// What a made backup restore says before the rooms its events lie in.
const TO_RECALL: &str = "\nto recall what it reinstated, name the room it lies in, as in parinn event search WORDS --room ID: ";

/// ADM-06, I1: what a person recalled before the backup they recall
/// identically on another node, where it counts as received.
#[test]
fn a_backup_restore_recalls_every_event_identically() {
    let (dir, _) = recorded();
    let source = testkit::repo_root().join(TRANSCRIPT);
    let transcript = testkit::place_transcript(dir.path(), &source).unwrap();
    parinn(
        dir.path(),
        &["ingest", "--path", transcript.to_str().unwrap()],
    );
    let (ranges, address) = (ranges(dir.path()), long_prompt(dir.path()));
    let before = Recalled::from(dir.path(), &ranges);
    let held = events(&store_in(dir.path()));
    let count = held.values().map(Vec::len).sum::<usize>();
    assert_eq!((ranges.len(), before.events.len()), (3, count));
    let copy = back_up(dir.path());
    let other = TempDir::new().unwrap();
    let home = other.path();
    let copy = carried(&copy, home);
    let brought = files(Path::new(&copy));

    let made = parinn(home, &["backup", "restore", &copy, "--yes"]);

    let line = format!(" reinstates {count} events of 3 writers, ");
    assert!(made.contains(&line), "{made}");
    let after = Recalled::from(home, &ranges);
    assert_eq!(after.events, before.events);
    assert_eq!(after.origins, BTreeSet::from(["origin=peer".to_owned()]));
    let own = gained(home, &held);
    let arrivals = own.iter().filter(|k| **k == EventKind::Arrival);
    assert_eq!(arrivals.count(), ranges.len(), "{own:?}");
    parinn(home, &["verify"]);
    let (_, room) = made.trim_end().split_once(TO_RECALL).unwrap();
    let found = parinn(home, &["event", "search", "rename", "--room", room]);
    assert!(found.contains(&format!("\n{address} ")), "{found}");
    a_purge_there_stands(home, &address, &copy);
    assert!(files(Path::new(&copy)) == brought, "the copy changed");
}

/// ADM-06, SEC-05: a transcript line ingest streams into the payload
/// store, as it is longer than ingest holds, comes back whole.
#[test]
fn a_backup_restore_reinstates_a_streamed_line_whole() {
    let (dir, transcript) = recorded();
    let text = "rename the module ".repeat((8 << 20) / 18 + 1);
    prompt(dir.path(), &transcript, &text);
    let held = events(&store_in(dir.path()));
    let streamed = |e: &Stored| e.payload.as_ref().is_some_and(|p| p.size > 8 << 20);
    assert!(held.values().flatten().any(streamed));
    let copy = back_up(dir.path());
    let other = TempDir::new().unwrap();
    let copy = carried(&copy, other.path());

    parinn(other.path(), &["backup", "restore", &copy, "--yes"]);

    gained(other.path(), &held);
    let payloads = |dir: &Path| files(&dir.join("payloads"));
    assert!(payloads(&other.path().join(".parinn")) == payloads(Path::new(&copy)));
    parinn(other.path(), &["verify"]);
}

/// SEC-31, ADM-06: a purge of the event at `address` names the copy as a
/// backup it did not erase, and another backup restore of that copy
/// reinstates nothing. Both wait for a risk acceptance, as the run it
/// brought leaves the residual risks open (OWN-22).
#[track_caller]
fn a_purge_there_stands(home: &Path, address: &str, copy: &str) {
    parinn(home, &["risk-acceptance", "record"]);
    let purged = parinn(home, &["purge", "--range", address]);
    let listed = format!(
        "backups this purge did not erase, which may still hold the purged content:\n  {copy}\n"
    );
    assert!(purged.ends_with(&listed), "{purged}");
    let held = events(&store_in(home));
    let payloads = files(&home.join(".parinn/payloads"));

    let again = parinn(home, &["backup", "restore", copy, "--yes"]);

    let nothing = format!(
        "this node holds every event of the copy at {copy} already, and content purged here \
         stays purged: there is nothing to reinstate\n"
    );
    assert_eq!(again, nothing);
    assert_eq!(gained(home, &held), []);
    assert!(files(&home.join(".parinn/payloads")) == payloads);
    let shown = parinn(home, &["event", "expand", address]);
    assert!(shown.contains("\ntombstone "), "{shown}");
    parinn(home, &["verify"]);
}

/// ADM-06: a person sees what a backup restore would do before anything
/// changes.
#[test]
fn a_preview_of_a_backup_restore_changes_nothing_but_starts_the_node() {
    let (_dir, copy) = backed_up();
    let started = TempDir::new().unwrap();
    parinn(started.path(), &["event", "search", "nothing"]);
    let other = TempDir::new().unwrap();
    let home = other.path();
    let copy = carried(&copy, home);
    let brought = files(Path::new(&copy));

    let preview = parinn(home, &["backup", "restore", &copy]);

    assert!(preview.contains(" would reinstate "), "{preview}");
    assert!(
        preview.ends_with("\npass --yes to make this backup restore\n"),
        "{preview}"
    );
    let none = Logs::new();
    assert_eq!(gained(home, &none), gained(started.path(), &none));
    let held = events(&store_in(home));
    let said = parinn(home, &["backup", "restore", &copy, "--json"]);
    let said: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(said["made"], false);
    assert_eq!(gained(home, &held), []);
    assert!(!home.join(".parinn/payloads").exists());
    assert!(files(Path::new(&copy)) == brought, "the copy changed");
}

/// Copies the directory `from` to `to`, its permissions too.
fn copied(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    fs::set_permissions(to, fs::metadata(from).unwrap().permissions()).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let (from, to) = (entry.path(), to.join(entry.file_name()));
        if from.is_dir() {
            copied(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

/// A home as [`recorded`] makes it, whose risks a person accepted
/// (OWN-22), set back with its transcript to how both were before a later
/// prompt, and the transcript and a backup that holds that prompt.
fn set_back() -> (TempDir, PathBuf, String) {
    let (dir, path) = recorded();
    let (home, earlier) = (dir.path().join(".parinn"), dir.path().join("earlier"));
    parinn(dir.path(), &["risk-acceptance", "record"]);
    copied(&home, &earlier);
    let lines = fs::read(&path).unwrap();
    prompt(dir.path(), &path, "a later prompt");
    let copy = back_up(dir.path()).to_str().unwrap().to_owned();
    fs::remove_dir_all(&home).unwrap();
    fs::rename(&earlier, &home).unwrap();
    fs::write(&path, lines).unwrap();

    (dir, path, copy)
}

/// The refused segment of each writer of the copy at `copy` that `held`
/// does not hold whole, as a backup restore names it, and `why`.
fn refused_segments(copy: &str, held: &Logs, why: &str) -> Vec<String> {
    let mut logs = events(&Path::new(copy).join("store.db"));
    logs.retain(|w, log| !held.get(w).is_some_and(|h| h.starts_with(log)));
    let named = |(w, log): (&WriterId, &Vec<Stored>)| {
        let last = log.len();
        format!("segment {w}:1-{last} and every later one of that writer: {why}")
    };

    logs.iter().map(named).collect()
}

/// The segments that the lines of `said` starting with `does` name.
fn refused_in<'a>(said: &'a str, does: &str) -> Vec<&'a str> {
    said.lines().filter_map(|l| l.strip_prefix(does)).collect()
}

/// PRV-09, REC-21: what a copy holds of this node's own writers beyond
/// their logs here, the later prompt and the hook observation its ingest
/// recorded in the device seat, is refused, and each refusal recorded.
#[test]
fn a_backup_restore_refuses_the_later_events_of_this_nodes_own_writers() {
    let (dir, _, copy) = set_back();
    let home = dir.path();
    let held = events(&store_in(home));
    let why =
        "claims a writer of this node; this parinn cannot reinstate this node's own writers yet";
    let refused = refused_segments(&copy, &held, why);
    let preview = parinn(home, &["backup", "restore", &copy]);
    assert_eq!(refused_in(&preview, "would refuse "), refused);
    assert_eq!(gained(home, &held), []);

    let (code, said) = ran(home, &["backup", "restore", &copy, "--yes"]);

    assert_eq!(code, Some(3), "{said}");
    assert_eq!(refused_in(&said, "refuses "), refused);
    assert_eq!(gained(home, &held), [EventKind::SegmentRefusal; 2]);
    parinn(home, &["verify"]);
}

/// PEER-10: of two events at one seq the first this node saw stays, and
/// `parinn verify` reports the other as refused.
#[test]
fn a_backup_restore_refuses_a_second_event_at_one_seq_and_verify_reports_it() {
    let (dir, path, copy) = set_back();
    let home = dir.path();
    prompt(home, &path, "another prompt");
    let held = events(&store_in(home));
    parinn(home, &["verify"]);
    let why = "second event at one seq; once it is refused, every later parinn verify reports \
               the integrity status refused and exits 3";

    let (code, said) = ran(home, &["backup", "restore", &copy, "--yes"]);

    assert_eq!(code, Some(3), "{said}");
    let refused = refused_segments(&copy, &held, why);
    assert_eq!(refused_in(&said, "refuses "), refused);
    assert_eq!(gained(home, &held), [EventKind::SegmentRefusal; 2]);
    let (code, said) = ran(home, &["verify"]);
    assert_eq!(code, Some(3), "{said}");
    assert!(
        said.starts_with("parinn verify: refused: writer "),
        "{said}"
    );
    assert!(said.contains(" holds two events at seq 2: "), "{said}");
}
