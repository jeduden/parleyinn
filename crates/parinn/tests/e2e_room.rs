//! A room created with `parinn room create` takes a pin from this node's
//! device seat in it (LANE-35). Until the run joins the room no restore
//! block holds that pin; then its blocks do, and a compaction that may be
//! of its subagent's run too names it (LANE-23, PIN-10, INJ-05). The
//! built core, in an isolated home, every start confined (ENG-12), the
//! run's MCP server under a stand-in harness.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]
#![allow(
    clippy::panic,
    reason = "a start the confinement refuses fails the test with its message"
)]

use std::path::{Path, PathBuf};
use std::process::Output;

use audit::log::Log;
use serde_json::{Value, json};
use store::Store;
use testkit::TempDir;
use testkit::boundary::{Component, Confinement};
use testkit::harness::{Harness, wait_until};
use testkit::transcript::{append_lines, recorded_call, uuid};

const CORE: &str = env!("CARGO_BIN_EXE_parinn");
/// A hook budget no slow machine passes.
const HOOK_BUDGET: (&str, &str) = ("PARINN_TEST_HOOK_BUDGET_MS", "20000");

fn core() -> Confinement {
    Confinement::of(Component::Core).unwrap_or_else(|e| panic!("{e}"))
}

const SESSION: &str = "686aa14f-b535-45bc-9ed0-5400ea84bec7";

/// The transcript of the harness session's main run.
fn transcript(home: &Path) -> PathBuf {
    home.join(format!(".claude/projects/-w-my-app/{SESSION}.jsonl"))
}

/// The `SessionStart` hook input of the harness session, as it began as
/// `source`.
fn start_input(home: &Path, source: &str) -> Value {
    json!({
        "session_id": SESSION,
        "transcript_path": transcript(home),
        "cwd": "/w/my_app",
        "hook_event_name": "SessionStart",
        "source": source,
    })
}

/// Runs the `SessionStart` hook for the harness session, as it began as
/// `source`.
#[track_caller]
fn session_start(home: &Path, source: &str) -> Output {
    let input = start_input(home, source).to_string();

    core()
        .run_in(
            Path::new(CORE),
            &["hook", "SessionStart"],
            home,
            &[HOOK_BUDGET],
            Some(input.as_bytes()),
        )
        .unwrap_or_else(|e| panic!("{e}"))
}

fn context(out: &Output) -> String {
    assert!(out.status.success(), "{:?}", out.status);
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        answer["hookSpecificOutput"]["hookEventName"],
        "SessionStart"
    );

    answer["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Runs `args` at a terminal, returning what they print.
#[track_caller]
fn at_terminal(home: &Path, args: &[&str]) -> String {
    let out = core()
        .run_at_terminal(Path::new(CORE), args, home, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(out.status.success(), "{args:?}: {out:?}");

    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_pin_of_a_created_room_reaches_no_restore_block_and_the_record_verifies() {
    let home = TempDir::new().unwrap();
    let room = at_terminal(home.path(), &["room", "create", "release"]);
    let room = room.trim();
    at_terminal(home.path(), &["pin", "add", "A personal pin."]);
    at_terminal(
        home.path(),
        &["pin", "add", "--room", room, "A pin of the created room."],
    );

    for source in ["compact", "startup"] {
        let out = session_start(home.path(), source);
        let restored = String::from_utf8_lossy(&out.stdout);
        assert!(!restored.contains("created room"), "{source}: {restored}");
        if source == "compact" {
            assert!(context(&out).contains("A personal pin."));
        }
    }
    let listed = at_terminal(home.path(), &["pin", "list"]);
    assert!(listed.contains("A pin of the created room."), "{listed}");
    let verified = at_terminal(home.path(), &["verify"]);
    assert!(!verified.contains("void create room"), "{verified}");
}

/// A harness session whose main run a stand-in harness's MCP server
/// serves, beside a room its principal created and pinned to.
struct Served {
    dir: TempDir,
    harness: Harness,
    room: String,
    /// The id of the room's pin.
    pin: String,
}

/// The lines a block holds for the room's pin, under the room's id.
fn held(room: &str) -> String {
    format!("\nRoom {room}:\n- [constraint] A pin of the room.\n")
}

/// The line a block holds for the personal room's pin.
const PERSONAL: &str = "\n- [constraint] A personal pin.\n";

impl Served {
    #[track_caller]
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let home = dir.path();
        std::fs::create_dir_all(transcript(home).parent().unwrap()).unwrap();
        append_lines(&transcript(home), 2).unwrap();
        let room = at_terminal(home, &["room", "create", "release"]);
        let room = room.trim().to_owned();
        at_terminal(home, &["pin", "add", "A personal pin."]);
        let pin = at_terminal(home, &["pin", "add", "--room", &room, "A pin of the room."]);
        let pin = pin.trim().strip_prefix("pinned at ").unwrap().to_owned();
        let mut harness = Harness::start(home, Path::new(CORE), true, &[HOOK_BUDGET]).unwrap();
        let input = start_input(home, "startup");
        harness.hook("SessionStart", &input).unwrap();
        let served = Self {
            dir,
            harness,
            room,
            pin,
        };
        wait_until("the MCP server to serve the run", || {
            Ok(served.is_served()? && served.events(None)?.is_some())
        })
        .unwrap();
        // The run leaves residual risks open, which the ask waits on.
        at_terminal(served.home(), &["risk-acceptance", "record"]);

        served
    }

    fn home(&self) -> &Path {
        self.dir.path()
    }

    /// Whether an MCP server serves the main run: its start marker then
    /// names the run's transcript and the run seat whose key it holds.
    fn is_served(&self) -> Result<bool, String> {
        let path = std::fs::canonicalize(transcript(self.home())).map_err(|e| e.to_string())?;
        // The first MCP server of a home makes the markers' directory.
        let markers = std::fs::read_dir(self.home().join(".parinn/mcp"));
        let markers = markers.into_iter().flatten().flatten();
        let mut named = markers.filter_map(|m| std::fs::read_to_string(m.path()).ok());

        Ok(named.any(|names| {
            names.lines().any(|line| Path::new(line) == path)
                && names
                    .lines()
                    .any(|line| line.starts_with("run-seat writer "))
        }))
    }

    /// The text of each event the record holds of the main run, or of its
    /// subagent `agent`; none without that run.
    fn events(&self, agent: Option<&str>) -> Result<Option<Vec<String>>, String> {
        let store = self.home().join(".parinn/store.db");
        let store = Store::open_read_only(&store).map_err(|e| e.to_string())?;
        let mut runs = store.runs_of(SESSION).map_err(|e| e.to_string())?;
        runs.retain(|r| r.agent_id.as_deref() == agent);
        let Some(run) = runs.first() else {
            return Ok(None);
        };
        let log = store.log(run.writer).map_err(|e| e.to_string())?;
        let texts = log.into_iter().filter_map(|e| e.content);

        Ok(Some(texts.map(|c| c.to_string()).collect()))
    }

    /// Asks at a terminal for the run to join the room, and gives the id
    /// of the seat it joined with.
    #[track_caller]
    fn join(&self) -> String {
        let args = ["run", "join", SESSION, &self.room, "--json"];
        let joined = at_terminal(self.home(), &args);
        let joined: Value = serde_json::from_str(&joined).unwrap();

        let seat = joined["seat"].as_str();
        seat.unwrap_or_else(|| panic!("{joined}")).to_owned()
    }

    /// What the MCP server answers the run's `n`th call of
    /// `room_join_request`, and whether it is an error. The line the call
    /// is on names its run (PRV-14), so the server reads it first.
    #[track_caller]
    fn join_request(&mut self, n: u64) -> (String, bool) {
        let id = format!("toolu_join{n}");
        let (mut line, _) = recorded_call("Bash").unwrap();
        line["message"]["content"][0]["id"] = json!(id);
        line["uuid"] = json!(uuid(n));
        let lines = std::fs::read_to_string(transcript(self.home())).unwrap();
        std::fs::write(transcript(self.home()), format!("{lines}{line}\n")).unwrap();
        wait_until("the MCP server to read the call's line", || {
            let read = self.events(None)?.unwrap_or_default();
            Ok(read.iter().any(|text| text.contains(&id)))
        })
        .unwrap();
        let params = json!({
            "name": "room_join_request",
            "arguments": {"room": self.room},
            "_meta": {"claudecode/toolUseId": id},
        });
        let reply = self.harness.request("tools/call", params).unwrap();
        let text = reply["result"]["content"][0]["text"].as_str();

        (
            text.unwrap_or_else(|| panic!("{reply}")).to_owned(),
            reply["result"]["isError"] == true,
        )
    }

    /// Starts the subagent `agent`, and waits for its run in the record.
    #[track_caller]
    fn start_subagent(&self, agent: &str) {
        let dir = transcript(self.home()).with_extension("");
        let dir = dir.join("subagents");
        std::fs::create_dir_all(&dir).unwrap();
        append_lines(&dir.join(format!("agent-{agent}.jsonl")), 1).unwrap();
        wait_until("the subagent's run in the record", || {
            Ok(self.events(Some(agent))?.is_some())
        })
        .unwrap();
    }

    /// The restore block of the harness session, as it began as `source`.
    #[track_caller]
    fn block(&self, source: &str) -> String {
        context(&session_start(self.home(), source))
    }

    /// The detail and counter of every audit entry.
    #[track_caller]
    fn audit_log(&self) -> String {
        let entries = Log::new(self.home().join(".parinn/audit")).entries();
        let line = |e: &audit::entry::Entry| {
            let counter = e.counter.as_deref().unwrap_or_default();
            format!("{} {counter}\n", e.detail)
        };

        entries.unwrap().iter().map(line).collect()
    }
}

#[test]
fn a_run_joins_a_room_on_its_principals_ask_and_never_on_its_own() {
    let mut served = Served::new();

    let (answer, is_error) = served.join_request(1);
    assert!(is_error, "{answer}");
    let audited = served.audit_log();
    assert!(audited.contains(" join_refused\n"), "{audited}");
    let block = served.block("compact");
    assert!(!block.contains(&served.room), "{block}");

    let seat = served.join();

    let (answer, is_error) = served.join_request(2);
    assert!(!is_error, "{answer}");
    let answer: Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(answer, json!({"room": served.room, "seat": seat}));
    let Served { dir, harness, .. } = served;
    harness.stop().unwrap();
    at_terminal(dir.path(), &["verify"]);
}

#[test]
fn a_compaction_restores_a_joined_rooms_pin_until_it_may_be_a_subagents_and_then_names_it() {
    let served = Served::new();
    served.join();

    for source in ["compact", "resume"] {
        let block = served.block(source);
        assert!(block.contains(&held(&served.room)), "{source}: {block}");
        assert!(block.contains(PERSONAL), "{source}: {block}");
    }
    let audited = served.audit_log();
    assert!(!audited.contains("restore_run_ambiguous"), "{audited}");

    served.start_subagent("a1");

    let block = served.block("compact");
    assert!(!block.contains("A pin of the room."), "{block}");
    let named = format!("id: 1\n- {} in room {}\n", served.pin, served.room);
    assert!(block.contains(&named), "{block}");
    assert!(block.contains(PERSONAL), "{block}");
    let audited = served.audit_log();
    assert!(audited.contains(" restore_run_ambiguous\n"), "{audited}");
    // A harness resume is the main run's.
    let block = served.block("resume");
    assert!(block.contains(&held(&served.room)), "{block}");
    served.harness.stop().unwrap();
}
