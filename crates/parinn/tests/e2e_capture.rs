//! Capture off, end to end (ADM-02): `parinn uninstall` at a terminal
//! stops the capture of a harness session already running, where nothing
//! in the harness's settings registers ParleyInn, as after a plugin
//! install. `parinn capture on` resumes it, and once its MCP server
//! stopped `parinn ingest` reads what it left. The built core runs in an
//! isolated home, every start confined to its boundary (ENG-12): the hook
//! handlers and the MCP server below the stand-in harness, the person's
//! commands at a terminal.

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]
#![allow(
    clippy::panic,
    reason = "a start the confinement refuses fails the test with its message"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use administration::origin::is_device_seat;
use record::id::{Address, Seq, WriterId};
use serde_json::{Value, json};
use store::Store;
use testkit::TempDir;
use testkit::boundary::{Component, Confinement};
use testkit::harness::{Harness, wait_until};
use testkit::transcript::append_lines;

const CORE: &str = env!("CARGO_BIN_EXE_parinn");
const SESSION: &str = "686aa14f-b535-45bc-9ed0-5400ea84bec7";
const PIN: &str = "Never push to main; open a pull request instead.";

/// A hook budget no loaded machine reaches: a hook handler stopped at its
/// own would hold nothing whether capture is on or off.
const ENV: [(&str, &str); 1] = [("PARINN_TEST_HOOK_BUDGET_MS", "20000")];

fn core() -> Confinement {
    Confinement::of(Component::Core).unwrap_or_else(|e| panic!("{e}"))
}

/// What the person sees of the command `args`, run in `home` at a
/// terminal.
#[track_caller]
fn person(home: &Path, args: &[&str]) -> String {
    let out = core()
        .run_at_terminal(Path::new(CORE), args, home, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    let shown = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{args:?}: {shown}");

    shown
}

/// What `parinn status` says of `home`.
#[track_caller]
fn status(home: &Path) -> Value {
    serde_json::from_str(&person(home, &["status", "--json"])).unwrap()
}

/// What `parinn verify` exits with in `home`, and says on stderr.
#[track_caller]
fn verify(home: &Path) -> (Option<i32>, String) {
    let out = core()
        .run(Path::new(CORE), &["verify"], home)
        .unwrap_or_else(|e| panic!("{e}"));

    (out.status.code(), String::from_utf8(out.stderr).unwrap())
}

fn store(home: &Path) -> Store {
    Store::open(&home.join(".parinn/store.db")).unwrap()
}

/// The number and address of each line of `transcript` the record in
/// `home` holds.
fn recorded(home: &Path, transcript: &Path) -> Vec<(u64, Address)> {
    let store = store(home);
    let path = fs::canonicalize(transcript).unwrap();
    let generations = store.generations(path.to_str().unwrap()).unwrap();

    generations
        .iter()
        .flat_map(|generation| store.placed(generation.id).unwrap())
        .map(|placed| (placed.place.line, placed.address))
        .collect()
}

/// The number of each of those lines, in line order.
fn recorded_lines(home: &Path, transcript: &Path) -> Vec<u64> {
    let recorded = recorded(home, transcript);

    recorded.into_iter().map(|(line, _)| line).collect()
}

/// The last event the device seat in `home` recorded.
fn device_head(home: &Path) -> Address {
    let store = store(home);
    let seats = store.seats().unwrap();
    let writer = seats.iter().find(|s| is_device_seat(s)).unwrap().writer;

    Address::new(writer, store.head(writer).unwrap().unwrap())
}

/// What capture recorded so far: the last event of each run seat's log,
/// and how many hook observations and prompt commitments the store holds,
/// and how many observations wait beside it.
#[derive(Debug, PartialEq, Eq)]
struct Captured {
    runs: Vec<(WriterId, Option<Seq>)>,
    observations: i64,
    commitments: i64,
    beside: usize,
}

/// A running harness session whose MCP server serves its run.
struct Session {
    home: TempDir,
    transcript: PathBuf,
    harness: Harness,
}

impl Session {
    /// Starts it in `home` on a transcript of `lines` lines, and waits
    /// until its MCP server holds its session binding and recorded them.
    #[track_caller]
    fn start(home: TempDir, lines: u64) -> Self {
        let dir = home.path().join(".claude/projects/-w-my-app");
        fs::create_dir_all(&dir).unwrap();
        let transcript = dir.join(format!("{SESSION}.jsonl"));
        append_lines(&transcript, lines).unwrap();
        let harness = Harness::start(home.path(), Path::new(CORE), true, &ENV).unwrap();
        let mut session = Self {
            home,
            transcript,
            harness,
        };
        session.hook("SessionStart", &json!({"source": "startup"}));
        session.wait_for_binding("held");
        session.wait_for_lines(lines);

        session
    }

    /// Turns capture off, as the person does, and waits until its MCP
    /// server serves no run; what `parinn uninstall` showed. Its recorded
    /// run leaves the residual risks open, so turning capture off needs
    /// them accepted (OWN-22).
    #[track_caller]
    fn turn_capture_off(&mut self) -> String {
        person(self.home.path(), &["risk-acceptance", "record"]);
        let shown = person(self.home.path(), &["uninstall"]);
        self.wait_until_serving(false);
        self.wait_for_binding("held");

        shown
    }

    /// Ends it, its MCP server stopped by itself; its home and transcript.
    #[track_caller]
    fn stop(self) -> (TempDir, PathBuf) {
        self.harness.stop().unwrap();

        (self.home, self.transcript)
    }

    /// The input of its hook `name`: the common fields and `fields`.
    fn input(&self, name: &str, fields: &Value) -> Value {
        let mut input = json!({
            "session_id": SESSION,
            "transcript_path": self.transcript,
            "cwd": self.home.path(),
            "hook_event_name": name,
        });
        for (key, value) in fields.as_object().unwrap() {
            input[key] = value.clone();
        }

        input
    }

    /// Runs its hook `name`, as the harness does.
    #[track_caller]
    fn hook(&mut self, name: &str, fields: &Value) {
        let input = self.input(name, fields);
        self.harness.hook(name, &input).unwrap();
    }

    /// What its `SessionStart` hook hands the model as it resumes.
    #[track_caller]
    fn context(&self) -> String {
        let input = self.input("SessionStart", &json!({"source": "resume"}));
        let out: Output = core()
            .run_in(
                Path::new(CORE),
                &["hook", "SessionStart"],
                self.home.path(),
                &ENV,
                Some(input.to_string().as_bytes()),
            )
            .unwrap_or_else(|e| panic!("{e}"));
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();

        answer["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// What its MCP server answers a call of `tool` that names no tool-use
    /// id, so that no run is found for it.
    #[track_caller]
    fn call(&mut self, tool: &str, arguments: &Value) -> Value {
        let params = json!({"name": tool, "arguments": arguments});
        let reply = self.harness.request("tools/call", params).unwrap();
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();

        serde_json::from_str(text).unwrap()
    }

    /// Waits until its MCP server says its session binding is `state`.
    #[track_caller]
    fn wait_for_binding(&mut self, state: &str) {
        let what = format!("the MCP server to say its session binding is {state}");
        wait_until(&what, || {
            Ok(self.call("mcp_server_get", &json!({}))["session_binding"] == state)
        })
        .unwrap();
    }

    /// Waits until its MCP server serves its run, or no run: one that
    /// serves a run refuses a call that names no tool-use id, and one that
    /// serves none answers it (PRV-14).
    #[track_caller]
    fn wait_until_serving(&mut self, serving: bool) {
        let call = json!({"name": "pin_list", "arguments": {"scope": "room"}});
        wait_until(&format!("the MCP server's serving to be {serving}"), || {
            let reply = self.harness.request("tools/call", call.clone())?;
            Ok(reply["result"]["isError"] == serving)
        })
        .unwrap();
    }

    /// Waits until the record holds `lines` lines of its transcript.
    #[track_caller]
    fn wait_for_lines(&self, lines: u64) {
        wait_until(&format!("{lines} recorded lines"), || {
            Ok(self.recorded().len() as u64 >= lines)
        })
        .unwrap();
    }

    /// The number and address of each line of its transcript the record
    /// holds.
    fn recorded(&self) -> Vec<(u64, Address)> {
        recorded(self.home.path(), &self.transcript)
    }

    /// What the first event in each run seat's log since `before` cites:
    /// the last event it saw in each other log of its room (REC-10).
    fn first_cites_since(&self, before: &Captured) -> Vec<Vec<Address>> {
        let store = store(self.home.path());
        let head_before = |writer| {
            let known = before.runs.iter().find(|(run, _)| *run == writer);
            known.and_then(|(_, head)| *head)
        };

        self.captured()
            .runs
            .into_iter()
            .filter_map(|(writer, _)| {
                let first = head_before(writer).map_or(Some(Seq::FIRST), Seq::next)?;
                store.event(Address::new(writer, first)).unwrap()
            })
            .map(|event| event.link.header.heads.iter().map(|h| h.address).collect())
            .collect()
    }

    fn captured(&self) -> Captured {
        let store = store(self.home.path());
        let runs = store
            .seats()
            .unwrap()
            .iter()
            .filter(|seat| !is_device_seat(seat))
            .map(|seat| (seat.writer, store.head(seat.writer).unwrap()))
            .collect();
        let home = self.home.path().join(".parinn");
        let db = rusqlite::Connection::open(home.join("store.db")).unwrap();
        let rows = |table: &str| {
            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        };

        Captured {
            runs,
            observations: rows("hook_observations"),
            commitments: rows("prompt_commitments"),
            beside: fs::read_dir(home.join("held-observations")).map_or(0, Iterator::count),
        }
    }
}

#[test]
fn uninstall_stops_a_running_harness_session_s_capture_until_capture_is_on_again() {
    let home = TempDir::new().unwrap();
    person(home.path(), &["pin", "add", "--type", "constraint", PIN]);
    let mut session = Session::start(home, 2);
    let first = session.recorded()[0].1;

    let shown = session.turn_capture_off();
    assert!(shown.starts_with("turning capture off: "), "{shown}");

    let before = session.captured();
    append_lines(&session.transcript, 2).unwrap();
    let context = session.context();
    session.hook("SessionStart", &json!({"source": "resume"}));
    session.hook(
        "UserPromptSubmit",
        &json!({"prompt_id": "p1", "permission_mode": "default", "prompt": "go on"}),
    );
    session.hook("SessionEnd", &json!({"reason": "other"}));

    // Each hook handler has ended, so it wrote what it writes. The MCP
    // server still runs: what it recorded only later shows further down.
    assert_eq!(session.captured(), before);
    assert!(context.contains(PIN), "{context}");
    let address = format!("{}:{}", first.writer, first.seq);
    let recalled = session.call("event_get", &json!({"address": address, "scope": "room"}));
    assert!(
        recalled["items"][0]["content"]
            .as_str()
            .is_some_and(|line| line.contains("line 1")),
        "{recalled}"
    );
    assert_eq!(status(session.home.path())["capture"], "off");

    let while_off = device_head(session.home.path());
    person(session.home.path(), &["capture", "on"]);
    session.wait_for_lines(4);
    // The device seat's next event was the act that turned capture on. The
    // first event in each run seat's log since cites that act or a later
    // one, so the MCP server recorded none before it.
    let first_cites = session.first_cites_since(&before);
    assert!(!first_cites.is_empty(), "no run seat's log grew");
    for cited in first_cites {
        assert!(
            cited
                .iter()
                .any(|at| at.writer == while_off.writer && at.seq > while_off.seq),
            "past {while_off}: {cited:?}"
        );
    }
    session.wait_until_serving(true);
    let (home, transcript) = session.stop();
    let lines = recorded_lines(home.path(), &transcript);
    assert_eq!(lines, [1, 2, 3, 4], "each line once");
    assert_eq!(verify(home.path()), (Some(0), String::new()));
}

/// REC-13, ADM-09: once its MCP server stopped, nothing is left to read the
/// lines a harness session wrote while capture was off, so `parinn verify`
/// names their transcript, until the person has `parinn ingest` read them,
/// which capture off does not stop.
#[test]
fn lines_written_while_capture_is_off_stay_out_of_the_record_until_parinn_ingest() {
    let mut session = Session::start(TempDir::new().unwrap(), 2);
    session.turn_capture_off();
    append_lines(&session.transcript, 2).unwrap();

    let (dir, transcript) = session.stop();

    let home = dir.path();
    assert_eq!(recorded_lines(home, &transcript), [1, 2]);
    let left = |status: &Value| status["counters"]["ingest_remainder_left"]["total"].clone();
    assert_eq!(left(&status(home)), 1);
    let (code, said) = verify(home);
    assert_eq!(code, Some(3), "{said}");
    let short = format!("{SESSION}.jsonl holds lines the record lacks");
    assert!(said.contains(&short), "{said}");

    person(home, &["ingest", "--path", transcript.to_str().unwrap()]);
    assert_eq!(recorded_lines(home, &transcript), [1, 2, 3, 4]);
    assert_eq!(verify(home), (Some(0), String::new()));
    let status = status(home);
    assert_eq!(status["capture"], "off");
    assert_eq!(left(&status), 1, "counted once");
}
