//! A room created with `parinn room create` takes a pin from this node's
//! device seat in it (LANE-35). Until the run joins the room no restore
//! block holds that pin; then its blocks do. One ask seats the run and
//! its subagents, later ones included, so a compaction, which may be of
//! any of them, restores the pin. It only names it while a subagent has no
//! seat there, as one from before a restart of the MCP server has until
//! the harness continues it (LANE-23, PIN-10, INJ-05). The built core, in
//! an isolated home, every start confined (ENG-12), the run's MCP server
//! under a stand-in harness.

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
use store::{IngestedRun, Store};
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

/// The transcript of the harness session's main run, or of its subagent
/// `agent`.
fn transcript_of(home: &Path, agent: Option<&str>) -> PathBuf {
    let main = transcript(home);
    let subagents = main.with_extension("").join("subagents");

    agent.map_or(main, |id| subagents.join(format!("agent-{id}.jsonl")))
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
        let restored = context(&session_start(home.path(), source));
        assert!(restored.contains("A personal pin."), "{source}: {restored}");
        assert!(!restored.contains("created room"), "{source}: {restored}");
    }
    let listed = at_terminal(home.path(), &["pin", "list"]);
    assert!(listed.contains("A pin of the created room."), "{listed}");
    let verified = at_terminal(home.path(), &["verify", "--json"]);
    let report: Value = serde_json::from_str(&verified).unwrap();
    assert_eq!(report["void_create_room_acts"], json!([]));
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

/// The entry of the subagent `agent` in the listing `listed`.
#[track_caller]
fn subagent_in<'a>(listed: &'a Value, agent: &str) -> &'a Value {
    let run = format!("{SESSION}/{agent}");
    let subagents = listed["subagents"].as_array().unwrap();

    subagents
        .iter()
        .find(|s| s["run"] == run)
        .unwrap_or_else(|| panic!("{listed}"))
}

/// The line a block holds for the personal room's pin.
const PERSONAL: &str = "\n- [constraint] A personal pin.\n";

/// Starts a harness with its MCP server, its harness session begun as
/// `source`.
#[track_caller]
fn harness(home: &Path, source: &str) -> Harness {
    let mut harness = Harness::start(home, Path::new(CORE), true, &[HOOK_BUDGET]).unwrap();
    let input = start_input(home, source);
    harness.hook("SessionStart", &input).unwrap();

    harness
}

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
        let harness = harness(home, "startup");
        let served = Self {
            dir,
            harness,
            room,
            pin,
        };
        served.wait_until_served(None);
        // The run leaves residual risks open, which the ask waits on.
        at_terminal(served.home(), &["risk-acceptance", "record"]);

        served
    }

    fn home(&self) -> &Path {
        self.dir.path()
    }

    /// Stops the harness and its MCP server, and resumes the harness
    /// session in another, whose MCP server serves the main run once it
    /// goes on.
    #[track_caller]
    fn restarted(self) -> Self {
        let Self {
            dir,
            harness: stopped,
            room,
            pin,
        } = self;
        stopped.stop().unwrap();
        let harness = harness(dir.path(), "resume");
        let served = Self {
            dir,
            harness,
            room,
            pin,
        };
        served.go_on(None);

        served
    }

    /// Whether a running MCP server holds the key of a run seat of the
    /// main run, or of its subagent `agent`: its start marker then names
    /// that run seat's writer.
    fn is_served(&self, agent: Option<&str>) -> Result<bool, String> {
        // The first MCP server of a home makes the markers' directory.
        let markers = std::fs::read_dir(self.home().join(".parinn/mcp"));
        let markers = markers.into_iter().flatten().flatten();
        let named: Vec<String> = markers
            .filter_map(|m| std::fs::read_to_string(m.path()).ok())
            .collect();
        let runs = self.runs(agent)?;
        let mut lines = runs.iter().map(|r| format!("run-seat writer {}", r.writer));

        Ok(lines.any(|line| named.iter().any(|names| names.lines().any(|l| l == line))))
    }

    #[track_caller]
    fn wait_until_served(&self, agent: Option<&str>) {
        let what = format!("the MCP server to serve {agent:?}");
        wait_until(&what, || self.is_served(agent)).unwrap();
    }

    /// Has the harness append a line to the transcript of the main run, or
    /// of its subagent `agent`, whose first line starts that subagent, and
    /// waits until the MCP server holds the key of a run seat of that run.
    #[track_caller]
    fn go_on(&self, agent: Option<&str>) {
        let path = transcript_of(self.home(), agent);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        append_lines(&path, 1).unwrap();
        self.wait_until_served(agent);
    }

    /// What the record holds of the main run, or of its subagent `agent`:
    /// one for each MCP server that recorded it.
    fn runs(&self, agent: Option<&str>) -> Result<Vec<IngestedRun>, String> {
        let mut runs = self.store()?.runs_of(SESSION).map_err(|e| e.to_string())?;
        runs.retain(|r| r.agent_id.as_deref() == agent);

        Ok(runs)
    }

    fn store(&self) -> Result<Store, String> {
        let store = self.home().join(".parinn/store.db");

        Store::open_read_only(&store).map_err(|e| e.to_string())
    }

    /// The text of each event the record holds of the main run, or of its
    /// subagent `agent`; none without that run.
    fn events(&self, agent: Option<&str>) -> Result<Option<Vec<String>>, String> {
        let runs = self.runs(agent)?;
        let Some(run) = runs.first() else {
            return Ok(None);
        };
        let log = self.store()?.log(run.writer).map_err(|e| e.to_string())?;
        let texts = log.into_iter().filter_map(|e| e.content);

        Ok(Some(texts.map(|c| c.to_string()).collect()))
    }

    /// What `parinn run join` for the main run and the room prints at a
    /// terminal: an ask, unless that run has a seat there.
    #[track_caller]
    fn run_join(&self) -> String {
        at_terminal(self.home(), &["run", "join", SESSION, &self.room])
    }

    /// [`run_join`](Self::run_join), as JSON.
    #[track_caller]
    fn run_join_as_json(&self) -> Value {
        let args = ["run", "join", SESSION, &self.room, "--json"];

        serde_json::from_str(&at_terminal(self.home(), &args)).unwrap()
    }

    /// Asks at a terminal for the run to join the room, waits until the
    /// record holds `joins` joins to it, however long the command itself
    /// waited, and gives what the command then lists, as JSON.
    #[track_caller]
    fn ask_until_joined(&self, joins: usize) -> Value {
        let asked = self.run_join_as_json();
        assert!(asked["act"].is_string(), "{asked}");
        wait_until("the joins the ask covers", || {
            let joined = self.store()?.joined_seats(None);
            Ok(joined.map_err(|e| e.to_string())?.len() == joins)
        })
        .unwrap();
        let listed = self.run_join_as_json();
        assert_eq!(listed["act"], Value::Null, "{listed}");

        listed
    }

    /// Asks at a terminal for the run, which has no subagent, to join the
    /// room, and gives the id of the seat it joined with.
    #[track_caller]
    fn join(&self) -> String {
        let joined = self.ask_until_joined(1);

        let seat = joined["seat"].as_str();
        seat.unwrap_or_else(|| panic!("{joined}")).to_owned()
    }

    /// Waits until the subagent `agent` has a seat in the room, which the
    /// main run joined, with no further ask, and gives the seat's id.
    #[track_caller]
    fn wait_for_seat_of(&self, agent: &str) -> String {
        let mut seat = None;
        wait_until("the subagent's join", || {
            let listed = self.run_join_as_json();
            assert_eq!(listed["act"], Value::Null, "{listed}");
            seat = subagent_in(&listed, agent)["seat"]
                .as_str()
                .map(str::to_owned);
            Ok(seat.is_some())
        })
        .unwrap();

        seat.unwrap()
    }

    /// What the MCP server answers `room_join_request` as the `n`th call,
    /// of the main run or of its subagent `agent`, and whether it is an
    /// error.
    #[track_caller]
    fn join_request(&mut self, agent: Option<&str>, n: u64) -> (String, bool) {
        let arguments = json!({"room": self.room});

        self.call(agent, n, "room_join_request", &arguments)
    }

    /// The text of each item `pin_list`, naming nothing, returns to the
    /// main run as the `n`th call.
    #[track_caller]
    fn pin_list(&mut self, n: u64) -> Vec<String> {
        let (answer, is_error) = self.call(None, n, "pin_list", &json!({}));
        assert!(!is_error, "{answer}");
        let envelope: Value = serde_json::from_str(&answer).unwrap();
        let items = envelope["items"].as_array().unwrap().iter();

        items
            .map(|i| i["content"].as_str().unwrap().to_owned())
            .collect()
    }

    /// What the MCP server answers the `n`th call, one of `tool` with
    /// `arguments`, of the main run or of its subagent `agent`, and whether
    /// it is an error. The line the call is on names its run (PRV-14), so the
    /// server reads it first.
    #[track_caller]
    fn call(
        &mut self,
        agent: Option<&str>,
        n: u64,
        tool: &str,
        arguments: &Value,
    ) -> (String, bool) {
        let id = format!("toolu_call{n}");
        let (mut line, _) = recorded_call("Bash").unwrap();
        line["message"]["content"][0]["id"] = json!(id);
        line["uuid"] = json!(uuid(n));
        let path = transcript_of(self.home(), agent);
        let lines = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("{lines}{line}\n")).unwrap();
        wait_until("the MCP server to read the call's line", || {
            let read = self.events(agent)?.unwrap_or_default();
            Ok(read.iter().any(|text| text.contains(&id)))
        })
        .unwrap();
        let params = json!({
            "name": tool,
            "arguments": arguments,
            "_meta": {"claudecode/toolUseId": id},
        });
        let reply = self.harness.request("tools/call", params).unwrap();
        let text = reply["result"]["content"][0]["text"].as_str();

        (
            text.unwrap_or_else(|| panic!("{reply}")).to_owned(),
            reply["result"]["isError"] == true,
        )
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

    let (answer, is_error) = served.join_request(None, 1);
    assert!(is_error, "{answer}");
    let audited = served.audit_log();
    assert!(audited.contains(" join_refused\n"), "{audited}");
    let block = served.block("compact");
    assert!(!block.contains(&served.room), "{block}");

    let seat = served.join();

    let (answer, is_error) = served.join_request(None, 2);
    assert!(!is_error, "{answer}");
    let answer: Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(answer, json!({"room": served.room, "seat": seat}));
    let Served { dir, harness, .. } = served;
    harness.stop().unwrap();
    at_terminal(dir.path(), &["verify"]);
}

#[test]
fn pin_list_returns_a_run_the_pins_of_each_room_it_has_a_seat_in() {
    let mut served = Served::new();

    let before = served.pin_list(1);
    served.join();
    let joined = served.pin_list(2);

    assert_eq!(before, ["A personal pin."]);
    assert_eq!(joined, ["A personal pin.", "A pin of the room."]);
}

#[test]
fn one_ask_seats_a_run_and_its_subagents_whose_compactions_restore_the_rooms_pin() {
    let mut served = Served::new();
    served.go_on(Some("a1"));

    let joined = served.ask_until_joined(2);

    let a1 = subagent_in(&joined, "a1");
    assert_eq!(a1["run_seat_key_held"], true, "{joined}");
    let seat = a1["seat"].as_str().unwrap().to_owned();
    assert!(joined["seat"].is_string(), "{joined}");
    assert_ne!(joined["seat"], seat, "its own seat");
    for source in ["compact", "resume"] {
        let block = served.block(source);
        assert!(block.contains(&held(&served.room)), "{source}: {block}");
        assert!(block.contains(PERSONAL), "{source}: {block}");
    }

    served.go_on(Some("a2"));
    let later = served.wait_for_seat_of("a2");

    let listed = served.run_join();
    assert!(listed.contains(" already has a seat in room "), "{listed}");
    for (agent, seat) in [("a1", &seat), ("a2", &later)] {
        let line = format!("  subagent {SESSION}/{agent} has a seat there, run seat {seat}");
        assert!(listed.contains(&line), "{listed}");
    }
    let block = served.block("compact");
    assert!(block.contains(&held(&served.room)), "{block}");
    let audited = served.audit_log();
    assert!(!audited.contains("restore_run_ambiguous"), "{audited}");
    let (answer, is_error) = served.join_request(Some("a1"), 1);
    assert!(!is_error, "{answer}");
    let answer: Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(answer, json!({"room": served.room, "seat": seat}));
    let Served { dir, harness, .. } = served;
    harness.stop().unwrap();
    at_terminal(dir.path(), &["verify"]);
}

#[test]
fn a_subagent_from_before_an_mcp_servers_restart_joins_once_the_harness_continues_it() {
    let served = Served::new();
    served.go_on(Some("a1"));
    let served = served.restarted();

    served.ask_until_joined(1);

    let printed = served.run_join();
    let seated = format!(
        "run {SESSION} already has a seat in room {}, run seat ",
        served.room
    );
    assert!(printed.contains(&seated), "{printed}");
    let why = format!(
        "  subagent {SESSION}/a1 has no seat there: the run's MCP server does not hold its \
         run-seat key, so it joins once the harness continues it"
    );
    assert!(printed.contains(&why), "{printed}");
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

    served.go_on(Some("a1"));
    served.wait_for_seat_of("a1");

    let block = served.block("compact");
    assert!(block.contains(&held(&served.room)), "{block}");
    served.harness.stop().unwrap();
}
