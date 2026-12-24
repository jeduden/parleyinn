use std::cell::RefCell;
use std::fs::File;

use administration::act::Recorded;
use administration::home::Home;
use administration::join::JoinedSeat;
use administration::node::Node;
use administration::pin;
use ingest::live::{RunSeats, ingest_live};
use key::random::OsEntropy;
use redaction::Redactor;
use serde_json::{Value, json};
use store::Store;
use testkit::TempDir;

use super::*;
use crate::tests::{DEV, Process, audited};
use crate::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};

const SESSION: &str = "5e55a0de-0000-4000-8000-0000000000e1";

/// A line of a transcript.
const LINE: &str = "{\"type\":\"atis-latch\",\"atis\":\"\"}\n";

/// A run whose MCP server is the test itself: it holds the run's run
/// seat, and the lock of the start marker naming its transcript.
struct Served {
    p: Process,
    seats: RefCell<RunSeats>,
    room: String,
    marker: Option<File>,
}

/// The transcript of the main run of [`SESSION`], or of its subagent.
fn transcript(dir: &TempDir, subagent: Option<&str>) -> std::path::PathBuf {
    let project = dir.path().join(".claude/projects/-w-my-app");
    let path = match subagent {
        None => project.join(format!("{SESSION}.jsonl")),
        Some(id) => project
            .join(SESSION)
            .join("subagents")
            .join(format!("agent-{id}.jsonl")),
    };
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, LINE).unwrap();

    path
}

fn home(p: &Process) -> Home {
    Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap()
}

/// A [`Served`] run, `subagent`'s when given, its principal having
/// accepted the open residual risks and created a room.
fn served_run(subagent: Option<&str>) -> Served {
    let p = Process::new();
    let path = transcript(&p.dir, subagent);
    let mut seats = RunSeats::default();
    ingest_live(
        &home(&p),
        &path,
        &Redactor::new(&[]).unwrap().0,
        &ingest::Inputs::default(),
        &mut seats,
        None,
        &mut OsEntropy,
    )
    .unwrap()
    .unwrap();
    let markers = p.parinn_home().join("mcp");
    std::fs::create_dir_all(&markers).unwrap();
    crate::tests::set_mode(&markers, 0o700);
    let marker = markers.join("00.marker");
    std::fs::write(&marker, format!("{}\n", path.display())).unwrap();
    crate::tests::set_mode(&marker, 0o600);
    let marker = File::open(marker).unwrap();
    marker.try_lock().unwrap();
    let ok = |args: &[&str]| {
        let (code, out, err) = p.invoke(args, &DEV);
        assert_eq!(code, EXIT_OK, "{err}");
        out.trim_end().to_owned()
    };
    ok(&["risk-acceptance", "record"]);
    let room = ok(&["room", "create", "release"]);

    Served {
        p,
        seats: RefCell::new(seats),
        room,
        marker: Some(marker),
    }
}

impl Served {
    fn store(&self) -> Store {
        Store::open(&home(&self.p).store()).unwrap()
    }

    fn node(&self) -> Node {
        Node::find(&home(&self.p), &self.store()).unwrap()
    }

    /// The asks the record holds.
    fn asks(&self) -> Vec<Recorded> {
        let acts = pin::acts(&self.store(), &self.node()).unwrap();

        acts.into_iter().filter(|a| a.name == join::ASK).collect()
    }

    /// Takes up every ask, as the run's MCP server does.
    fn take_up(&self) {
        let (mut store, node) = (self.store(), self.node());
        for act in self.asks() {
            let address = Address::new(act.writer, act.seq);
            let ask = join::ask_at(&store, node.this(), address).unwrap().unwrap();
            let mut seats = self.seats.borrow_mut();
            seats.join(&mut store, &node, &ask, &mut OsEntropy).unwrap();
        }
    }

    /// Runs `parinn run join` with `args`, its server taking up the ask
    /// at the first pause when `answers`.
    fn join(&self, args: &[&str], answers: bool) -> (u8, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let pause = || {
            if answers {
                self.take_up();
            }
        };
        let wait = Wait {
            looks: 2,
            pause: &pause,
        };
        let args = ["join"].iter().chain(args).map(|a| (*a).to_owned());
        let code = self
            .p
            .with_context(&DEV, |ctx| run_with(args, ctx, &wait, &mut out, &mut err));

        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    /// The seats the run joined with, and the run seat in the personal
    /// room its server holds.
    fn joined(&self) -> (Vec<JoinedSeat>, SeatId) {
        let store = self.store();
        let writer = self.seats.borrow().runs()[0].1;
        let seat = store.seat(writer).unwrap().unwrap().seat;
        let found = join::joined_seats(&store, self.node().this(), &[seat].into()).unwrap();

        (found, seat)
    }
}

/// The details counted under `principal_act_refused`.
fn refused_details(p: &Process) -> Vec<String> {
    audited(p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("principal_act_refused"))
        .map(|e| e.detail)
        .collect()
}

#[test]
fn an_ask_joins_the_run_and_prints_its_seat_and_what_the_ask_covers() {
    let s = served_run(None);

    let (code, out, err) = s.join(&[SESSION, &s.room], true);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let (joined, seat) = s.joined();
    assert_eq!(joined.len(), 1);
    let room = &s.room;
    assert_eq!(
        out,
        format!(
            "run {SESSION} joined room {room} as run seat {}, with the contributor role\n\
             this ask covers the branches the room names later by branch links: \
             the run's events on them then go to that room\n",
            joined[0].seat
        )
    );
    let asks = s.asks();
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].content["room"], json!(room));
    assert_eq!(
        asks[0].content["personal_room_seat"],
        json!(seat.to_string())
    );
    let device = s.store().seat(asks[0].writer).unwrap().unwrap();
    assert_eq!(
        device.room.to_string(),
        *room,
        "the act is on the room (OWN-02)"
    );
}

#[test]
fn an_ask_as_json_names_the_run_the_room_the_seat_and_the_act() {
    let s = served_run(None);

    let (code, out, _) = s.join(&[SESSION, "--json", &s.room], true);

    assert_eq!(code, EXIT_OK);
    let v: Value = serde_json::from_str(&out).unwrap();
    let act = &s.asks()[0];
    assert_eq!(
        v,
        json!({
            "run": SESSION,
            "room": s.room,
            "seat": s.joined().0[0].seat.to_string(),
            "act": Address::new(act.writer, act.seq).to_string(),
            "covers": join::COVERS,
        })
    );
}

#[test]
fn an_ask_its_server_has_not_taken_up_yet_is_recorded_and_says_so() {
    let s = served_run(None);

    let (code, out, err) = s.join(&[SESSION, &s.room], false);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(
        out.starts_with(&format!(
            "your ask is recorded, but run {SESSION} has not joined room {} yet: ",
            s.room
        )),
        "{out}"
    );
    assert!(out.contains("this ask covers the branches"), "{out}");
    assert_eq!(s.asks().len(), 1);
    s.take_up();
    assert_eq!(s.joined().0.len(), 1, "its server joins it later");

    let s = served_run(None);
    let (_, out, _) = s.join(&[SESSION, &s.room, "--json"], false);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["seat"], Value::Null);
}

#[test]
fn a_run_with_a_seat_in_the_room_takes_no_second_ask() {
    let s = served_run(None);
    s.join(&[SESSION, &s.room], true);
    let seat = s.joined().0[0].seat;

    let (code, out, err) = s.join(&[SESSION, &s.room], true);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let room = &s.room;
    assert_eq!(
        out,
        format!("run {SESSION} already has a seat in room {room}, run seat {seat}\n")
    );
    assert_eq!(s.asks().len(), 1);
    let (_, out, _) = s.join(&[SESSION, &s.room, "--json"], true);
    let v: Value = serde_json::from_str(&out).unwrap();
    let seat = seat.to_string();
    assert_eq!(
        v,
        json!({"run": SESSION, "room": s.room, "seat": seat, "act": null})
    );
    assert_eq!(s.joined().0.len(), 1);
}

#[test]
fn an_ask_naming_no_run_or_room_it_can_join_is_refused_audited_and_counted() {
    let s = served_run(None);
    let personal = s.node().personal_room().to_string();
    let absent = "0".repeat(64);
    let cases = [
        (
            ["nobody", s.room.as_str()],
            "no run \"nobody\" is in the record of this node",
            "refused: no such run in the record",
        ),
        (
            [SESSION, &absent],
            "this node holds no room \"0000",
            "refused: no such room on this node",
        ),
        (
            [SESSION, "release"],
            "this node holds no room \"release\"",
            "refused: no such room on this node",
        ),
        (
            [SESSION, &personal],
            "every run has a seat in your personal room from its first event; name another room",
            "refused: every run is in the personal room already",
        ),
    ];

    for (args, why, _) in &cases {
        let (code, out, err) = s.join(args, true);

        assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{args:?}");
        assert!(err.starts_with("parinn run join: "), "{err}");
        assert!(err.contains(why), "{err}");
    }
    let details: Vec<&str> = cases.iter().map(|(_, _, detail)| *detail).collect();
    assert_eq!(refused_details(&s.p), details);
    assert!(s.asks().is_empty());
}

#[test]
fn an_ask_for_a_run_no_mcp_server_serves_is_refused() {
    let mut s = served_run(None);
    s.marker = None;
    let args = [SESSION, s.room.as_str()];

    let (code, _, err) = s.join(&args, true);

    assert_eq!(code, EXIT_FAILURE);
    let why = format!(
        "no MCP server serves run {SESSION} now, so no join could be recorded; \
         ask while its harness session runs"
    );
    assert!(err.contains(&why), "{err}");
    let unserved = ["refused: no MCP server serves that run"];
    assert_eq!(refused_details(&s.p), unserved);
    assert!(s.asks().is_empty());
}

#[test]
fn an_ask_names_the_seat_the_server_holds_though_parinn_ingest_read_on() {
    let s = served_run(None);
    let path = transcript(&s.p.dir, None);
    std::fs::write(&path, LINE.repeat(2)).unwrap();
    let args = ["ingest", "--path", path.to_str().unwrap()];
    assert_eq!(s.p.invoke(&args, &DEV).0, EXIT_OK);
    assert_eq!(s.store().ingested_runs().unwrap().len(), 2);

    let (code, _, err) = s.join(&[SESSION, &s.room], true);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(s.joined().0.len(), 1);
}

#[test]
fn an_ask_for_a_run_only_parinn_ingest_recorded_is_refused() {
    let s = served_run(None);
    let ingested = s.store().ingested_runs().unwrap().remove(0);
    let mut store = s.store();
    let node = s.node();
    let seat = node
        .certify_ingest_seat(&home(&s.p), &mut store, &mut OsEntropy)
        .unwrap();
    for writer in [seat.writer, WriterId::derive(&[9; 32])] {
        let run = IngestedRun {
            writer,
            harness_session: "other".to_owned(),
            ..ingested.clone()
        };
        store.add_run(&run).unwrap();
    }

    let (code, _, err) = s.join(&["other", &s.room], true);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("no MCP server serves run other now"), "{err}");
    assert!(s.asks().is_empty());
}

#[test]
fn an_ask_for_a_subagents_run_is_refused() {
    let s = served_run(Some("a1"));
    let run = format!("{SESSION}/a1");

    let (code, _, err) = s.join(&[&run, &s.room], true);

    assert_eq!(code, EXIT_FAILURE);
    let why = format!("run {run} is a subagent's; name a main agent's run");
    assert!(err.contains(&why), "{err}");
    let subagent = ["refused: a subagent joins only under its parent's join"];
    assert_eq!(refused_details(&s.p), subagent);
    assert!(s.asks().is_empty());
}

#[test]
fn an_ask_without_a_terminal_is_refused_before_any_other_check() {
    let mut s = served_run(None);
    s.p.terminal = false;

    let (code, out, err) = s.join(&["nobody", "nowhere"], true);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("needs a terminal"), "{err}");
    let terminal = ["refused: no terminal on standard input and output"];
    assert_eq!(refused_details(&s.p), terminal);
}

#[test]
fn an_ask_is_refused_while_residual_risks_are_open_with_no_risk_acceptance() {
    let s = served_run(None);
    s.p.invoke(&["risk-acceptance", "withdraw"], &DEV);

    let (code, _, err) = s.join(&[SESSION, &s.room], true);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("(OWN-22)"), "{err}");
    assert!(s.asks().is_empty());
}

#[test]
fn a_run_command_the_verb_cannot_read_is_a_usage_error() {
    let p = Process::new();

    for (args, why) in [
        (&["run"][..], "parinn run: want join"),
        (&["run", "leave"], "parinn run: want join"),
        (
            &["run", "join"],
            "parinn run join: want a run and a room id",
        ),
        (
            &["run", "join", "r"],
            "parinn run join: want a run and a room id",
        ),
        (
            &["run", "join", "r", "o", "x"],
            "parinn run join: want a run and a room id",
        ),
        (
            &["run", "join", "--role", "r", "o"],
            "parinn run join: unknown flag \"--role\"",
        ),
    ] {
        let (code, _, err) = p.invoke(args, &DEV);
        assert_eq!((code, err.trim_end()), (EXIT_USAGE, why), "{args:?}");
    }
    assert!(!p.parinn_home().exists(), "nothing was opened");
}

#[test]
fn an_ask_reports_a_home_it_cannot_open_and_a_store_that_takes_none() {
    let p = Process::new();
    std::fs::create_dir_all(p.parinn_home()).unwrap();
    crate::tests::set_mode(&p.parinn_home(), 0o750);
    let (code, _, err) = p.invoke(&["run", "join", "r", "o"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("mode 0750 lets other OS users in"), "{err}");

    let s = served_run(None);
    let conn = rusqlite::Connection::open(home(&s.p).store()).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON events WHEN NEW.kind = 'principal_act' \
         BEGIN SELECT RAISE(ABORT, 'refused by the test'); END;",
    )
    .unwrap();
    let (code, out, err) = s.join(&[SESSION, &s.room], true);
    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("refused by the test"), "{err}");
}
