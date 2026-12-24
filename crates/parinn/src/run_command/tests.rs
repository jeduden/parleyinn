use std::cell::RefCell;
use std::fs::File;
use std::path::{Path, PathBuf};

use administration::act::Recorded;
use administration::join::JoinedSeat;
use administration::node::Node;
use administration::pin;
use ingest::live::{RunSeats, ingest_live};
use key::random::OsEntropy;
use record::id::Seq;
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

/// A run whose MCP server is the test itself: it holds the key of the
/// run's run seat and of its subagents' it serves, and the lock of the
/// start marker naming the run's transcript and those run seats.
struct Served {
    p: Process,
    seats: RefCell<RunSeats>,
    room: String,
    marker: RefCell<File>,
}

/// The transcript of the main run of [`SESSION`], or of its subagent.
fn transcript(dir: &TempDir, subagent: Option<&str>) -> PathBuf {
    transcript_in(dir, SESSION, subagent)
}

/// The transcript of the main run of the harness session `session`, or of
/// its subagent, one [`LINE`] longer at each call.
fn transcript_in(dir: &TempDir, session: &str, subagent: Option<&str>) -> PathBuf {
    let project = dir.path().join(".claude/projects/-w-my-app");
    let path = match subagent {
        None => project.join(format!("{session}.jsonl")),
        Some(id) => project
            .join(session)
            .join("subagents")
            .join(format!("agent-{id}.jsonl")),
    };
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let before = std::fs::read_to_string(&path).unwrap_or_default();
    std::fs::write(&path, before + LINE).unwrap();

    path
}

/// Ingests the transcript at `path` as the MCP server does that holds the
/// keys of `seats`.
fn ingest_into(p: &Process, path: &Path, seats: &mut RunSeats) {
    ingest_live(
        &home(p),
        path,
        &Redactor::new(&[]).unwrap().0,
        &ingest::Inputs::default(),
        seats,
        None,
        &mut OsEntropy,
    )
    .unwrap()
    .unwrap();
}

fn home(p: &Process) -> Home {
    Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap()
}

/// Where the start marker of the MCP server the test stands in for lies.
fn marker_of(p: &Process) -> PathBuf {
    marker_named(p, "00")
}

fn marker_named(p: &Process, name: &str) -> PathBuf {
    p.parinn_home().join("mcp").join(format!("{name}.marker"))
}

/// Leaves in `p`'s home the start marker of an MCP server that ingests
/// `path` and holds the keys of `seats`, in place of any left before.
/// The file holds its lock, as a running server's does.
fn leave_marker(p: &Process, path: &Path, seats: &RunSeats) -> File {
    leave_marker_at(marker_of(p), path, seats)
}

/// [`leave_marker`], the start marker lying at `marker`.
fn leave_marker_at(marker: PathBuf, path: &Path, seats: &RunSeats) -> File {
    let markers = marker.parent().unwrap();
    std::fs::create_dir_all(markers).unwrap();
    crate::tests::set_mode(markers, 0o700);
    let _ = std::fs::remove_file(&marker);
    let mut names = format!("{}\n", path.display());
    for (_, writer) in seats.runs() {
        names.push_str(&format!("run-seat writer {writer}\n"));
    }
    std::fs::write(&marker, names).unwrap();
    crate::tests::set_mode(&marker, 0o600);
    let marker = File::open(marker).unwrap();
    marker.try_lock().unwrap();

    marker
}

/// A [`Served`] run, `subagent`'s when given, its principal having
/// accepted the open residual risks and created a room.
fn served_run(subagent: Option<&str>) -> Served {
    let p = Process::new();
    let path = transcript(&p.dir, subagent);
    let mut seats = RunSeats::default();
    ingest_into(&p, &path, &mut seats);
    let marker = leave_marker(&p, &path, &seats);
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
        marker: RefCell::new(marker),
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

    /// Has the server ingest a new line of the subagent `agent`, so it
    /// holds the key of a run seat of it, which its start marker names.
    fn serve_subagent(&self, agent: &str) {
        let path = transcript(&self.p.dir, Some(agent));
        let mut seats = self.seats.borrow_mut();
        ingest_into(&self.p, &path, &mut seats);
        self.marker.replace(leave_marker(&self.p, &path, &seats));
    }

    /// Puts a new server in place of the one that ran, which holds the key
    /// of a new run seat of the main run alone.
    fn restart(&self) {
        let path = transcript(&self.p.dir, None);
        let mut seats = RunSeats::default();
        ingest_into(&self.p, &path, &mut seats);
        self.marker.replace(leave_marker(&self.p, &path, &seats));
        self.seats.replace(seats);
    }

    /// Takes up every ask, and joins the subagents under their main run's
    /// join, as the run's MCP server does.
    fn take_up(&self) {
        self.take_up_but(None);
    }

    /// [`take_up`](Self::take_up), the subagent `left` not joined yet.
    fn take_up_but(&self, left: Option<&str>) {
        self.take_up_asks();
        let (mut store, node) = (self.store(), self.node());
        let mut seats = self.seats.borrow_mut();
        for (run, room) in seats.subagents_to_join() {
            if run.agent_id.as_deref() != left {
                seats
                    .join_under(&mut store, &node, &run, room, &mut OsEntropy)
                    .unwrap();
            }
        }
    }

    fn take_up_asks(&self) {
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
        let pause = || {
            if answers {
                self.take_up();
            }
        };

        self.join_pausing(args, &pause)
    }

    /// Runs `parinn run join` with `args`, `pause` run between its two
    /// looks.
    fn join_pausing(&self, args: &[&str], pause: &dyn Fn()) -> (u8, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let wait = Wait { looks: 2, pause };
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
        self.joined_by(None)
    }

    /// The seat the subagent `agent` joined with, by the run seat its
    /// server holds.
    fn subagents_seat(&self, agent: &str) -> SeatId {
        let (joined, _) = self.joined_by(Some(agent));
        assert_eq!(joined.len(), 1, "{agent}");

        joined[0].seat
    }

    fn joined_by(&self, agent: Option<&str>) -> (Vec<JoinedSeat>, SeatId) {
        let store = self.store();
        let runs = self.seats.borrow().runs().into_iter();
        let mut of_run = runs.filter(|(run, _)| run.agent_id.as_deref() == agent);
        let writer = of_run.next().unwrap().1;
        let seat = store.seat(writer).unwrap().unwrap().seat;
        let found = join::joined_seats(&store, self.node().this(), &[seat].into()).unwrap();

        (found, seat)
    }
}

/// The last line of an ask that was taken.
const COVERED: &str = "this ask covers every subagent of the run's harness session, later ones \
                       included, and the branches the room names later by branch links: their \
                       events on those branches then go to that room";

/// What a wait that ended with a join missing is audited as.
const WAITED: [&str; 3] = [
    "timed-out",
    "run join",
    "the run's MCP server did not record the join of the run and of each subagent whose run-seat \
     key it holds while the ask waited",
];

/// The details counted under `principal_act_refused`.
fn refused_details(p: &Process) -> Vec<String> {
    audited(p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("principal_act_refused"))
        .map(|e| e.detail)
        .collect()
}

/// The kind, operation and detail of each entry counted under
/// `join_refused`.
fn joins_refused(p: &Process) -> Vec<[String; 3]> {
    audited(p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("join_refused"))
        .map(|e| [e.kind, e.operation, e.detail])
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
             {COVERED}\n",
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
    assert!(joins_refused(&s.p).is_empty(), "nothing timed out");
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
            "subagents": [],
        })
    );
}

#[test]
fn an_ask_its_server_has_not_taken_up_yet_is_recorded_says_so_and_is_counted() {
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
    assert!(out.contains("this ask covers every subagent"), "{out}");
    assert_eq!(s.asks().len(), 1);
    assert_eq!(joins_refused(&s.p), [WAITED]);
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
        json!({"run": SESSION, "room": s.room, "seat": seat, "act": null, "subagents": []})
    );
    assert_eq!(s.joined().0.len(), 1);
}

/// The line of a subagent the server holds no run-seat key of, and that
/// has no seat in the room.
fn not_held(agent: &str) -> String {
    format!(
        "  subagent {SESSION}/{agent} has no seat there: the run's MCP server does not hold its \
         run-seat key, so it joins once the harness continues it"
    )
}

/// An entry of the listing as JSON.
fn entry(agent: &str, seat: Option<SeatId>, held: bool) -> Value {
    json!({
        "run": format!("{SESSION}/{agent}"),
        "seat": seat.map(|s| s.to_string()),
        "run_seat_key_held": held,
    })
}

/// What the command printed with `--json`.
fn as_json(out: &str) -> Value {
    serde_json::from_str(out).unwrap()
}

#[test]
fn an_ask_lists_each_subagent_with_its_seat_or_why_it_has_none() {
    let s = served_run(None);
    s.serve_subagent("c3");
    s.restart();
    s.serve_subagent("b2");
    s.serve_subagent("a1");

    let (code, out, err) = s.join_pausing(&[SESSION, &s.room], &|| s.take_up_but(Some("b2")));

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let (seat, a1) = (s.joined().0[0].seat, s.subagents_seat("a1"));
    let (room, c3) = (&s.room, not_held("c3"));
    assert_eq!(
        out,
        format!(
            "run {SESSION} joined room {room} as run seat {seat}, with the contributor role\n  \
             subagent {SESSION}/a1 has a seat there, run seat {a1}\n  \
             subagent {SESSION}/b2 joins with it, but has not yet\n\
             {c3}\n\
             {COVERED}\n"
        )
    );
    assert_eq!(joins_refused(&s.p), [WAITED], "audited once");
}

#[test]
fn an_ask_as_json_lists_each_subagent_and_whether_its_key_is_held() {
    let s = served_run(None);
    s.serve_subagent("c3");
    s.restart();
    s.serve_subagent("b2");
    s.serve_subagent("a1");
    let args = [SESSION, &s.room, "--json"];

    let (code, out, _) = s.join_pausing(&args, &|| s.take_up_but(Some("b2")));

    assert_eq!(code, EXIT_OK);
    let v = as_json(&out);
    let a1 = s.subagents_seat("a1");
    let want = [
        entry("a1", Some(a1), true),
        entry("b2", None, true),
        entry("c3", None, false),
    ];
    assert_eq!(v["subagents"], json!(want));
    assert_eq!(v["seat"], json!(s.joined().0[0].seat.to_string()));
}

#[test]
fn an_ask_not_taken_up_yet_lists_the_subagents_that_join_with_the_run() {
    let s = served_run(None);
    s.serve_subagent("a1");

    let (_, out, _) = s.join(&[SESSION, &s.room], false);

    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 3, "{out}");
    assert!(lines[0].starts_with("your ask is recorded, but run "));
    let waits = format!("  subagent {SESSION}/a1 joins with it, but has not yet");
    assert_eq!(lines[1..], [waits.as_str(), COVERED]);
}

#[test]
fn an_ask_waits_for_no_subagent_whose_key_the_server_does_not_hold() {
    let s = served_run(None);
    s.serve_subagent("c3");
    s.restart();

    let (code, _, _) = s.join(&[SESSION, &s.room], true);

    assert_eq!(code, EXIT_OK);
    assert!(joins_refused(&s.p).is_empty(), "nothing timed out");
}

#[test]
fn an_ask_lists_a_subagent_that_started_while_it_waited() {
    let s = served_run(None);
    let pause = || {
        s.serve_subagent("a1");
        s.take_up();
    };

    let (_, out, _) = s.join_pausing(&[SESSION, &s.room, "--json"], &pause);

    let want = [entry("a1", Some(s.subagents_seat("a1")), true)];
    assert_eq!(as_json(&out)["subagents"], json!(want));
}

#[test]
fn a_run_with_a_seat_in_the_room_lists_its_subagents_without_waiting() {
    let s = served_run(None);
    s.serve_subagent("a1");
    s.join(&[SESSION, &s.room], true);
    s.serve_subagent("b2");
    let (seat, a1) = (s.joined().0[0].seat, s.subagents_seat("a1"));
    let no_pause = || panic!("the command waited");

    let (code, out, _) = s.join_pausing(&[SESSION, &s.room], &no_pause);
    let (_, json, _) = s.join_pausing(&[SESSION, &s.room, "--json"], &no_pause);

    assert_eq!(code, EXIT_OK);
    let room = &s.room;
    assert_eq!(
        out,
        format!(
            "run {SESSION} already has a seat in room {room}, run seat {seat}\n  \
             subagent {SESSION}/a1 has a seat there, run seat {a1}\n  \
             subagent {SESSION}/b2 joins with it, but has not yet\n"
        )
    );
    let want = [entry("a1", Some(a1), true), entry("b2", None, true)];
    assert_eq!(as_json(&json)["subagents"], json!(want));
    assert_eq!(s.asks().len(), 1);
    assert!(joins_refused(&s.p).is_empty(), "nothing timed out");
}

#[test]
fn a_subagents_newest_seat_counts_until_a_server_holds_a_new_run_seat_of_it() {
    let s = served_run(None);
    let args = [SESSION, &s.room, "--json"];
    s.serve_subagent("a1");
    s.join(&args, true);
    let first = s.subagents_seat("a1");
    s.restart();

    let (_, out, _) = s.join(&args, true);

    let earlier = [entry("a1", Some(first), false)];
    assert_eq!(as_json(&out)["subagents"], json!(earlier));

    s.serve_subagent("a1");
    let (_, out, _) = s.join(&args, true);
    let waits = [entry("a1", None, true)];
    assert_eq!(as_json(&out)["subagents"], json!(waits), "its new one");

    s.take_up();
    let second = s.subagents_seat("a1");
    s.restart();
    let (_, out, _) = s.join(&args, true);
    let newest = [entry("a1", Some(second), false)];
    assert_eq!(as_json(&out)["subagents"], json!(newest));
}

#[test]
fn a_subagent_of_another_harness_session_is_not_listed() {
    let s = served_run(None);
    let path = transcript_in(&s.p.dir, "other", Some("a1"));
    ingest_into(&s.p, &path, &mut s.seats.borrow_mut());

    let (_, out, _) = s.join(&[SESSION, &s.room, "--json"], true);

    assert_eq!(s.store().ingested_runs().unwrap().len(), 2);
    assert_eq!(as_json(&out)["subagents"], json!([]));
}

#[test]
fn a_subagent_another_running_server_holds_counts_as_not_held() {
    let s = served_run(None);
    let path = transcript(&s.p.dir, Some("a1"));
    let mut elsewhere = RunSeats::default();
    ingest_into(&s.p, &path, &mut elsewhere);
    let _held = leave_marker_at(marker_named(&s.p, "01"), &path, &elsewhere);

    let (_, out, _) = s.join(&[SESSION, &s.room], true);

    assert!(out.contains(&format!("\n{}\n", not_held("a1"))), "{out}");
    assert!(joins_refused(&s.p).is_empty(), "nothing timed out");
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
            "this node has no device seat in room \"0000",
            "refused: this node has no device seat in that room",
        ),
        (
            [SESSION, "release"],
            "this node has no device seat in room \"release\"",
            "refused: this node has no device seat in that room",
        ),
        (
            [SESSION, &personal],
            "every run has a seat in your personal room from its first event; name another room",
            "refused: every run has a seat in the personal room already",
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
fn an_ask_for_a_run_no_running_server_holds_a_run_seat_of_is_refused() {
    let s = served_run(None);
    let refused = |s: &Served| {
        let (code, _, err) = s.join(&[SESSION, &s.room], true);
        assert_eq!(code, EXIT_FAILURE);
        let why = format!(
            "no running MCP server holds the key of a run seat of run {SESSION}, so none could \
             record its join; ask again once the run goes on in its harness session"
        );
        assert!(err.contains(&why), "{err}");
    };

    // A server that started again ingests the transcript, but holds the
    // key of a run seat only once its run goes on (SEC-10).
    let path = transcript(&s.p.dir, None);
    let started_again = leave_marker(&s.p, &path, &RunSeats::default());
    s.marker.replace(started_again);
    refused(&s);
    // One that stopped cleared its start marker.
    std::fs::remove_file(marker_of(&s.p)).unwrap();
    refused(&s);

    let unserved = "refused: no running MCP server holds the key of a run seat of that run";
    assert_eq!(refused_details(&s.p), [unserved; 2]);
    assert!(s.asks().is_empty());
}

#[test]
fn an_ask_names_the_seat_the_server_holds_though_parinn_ingest_read_on() {
    let s = served_run(None);
    let path = transcript(&s.p.dir, None);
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
    assert!(err.contains("the key of a run seat of run other,"), "{err}");
    assert!(s.asks().is_empty());
}

#[test]
fn an_ask_for_a_subagents_run_is_refused() {
    let s = served_run(Some("a1"));
    let run = format!("{SESSION}/a1");

    let (code, _, err) = s.join(&[&run, &s.room], true);

    assert_eq!(code, EXIT_FAILURE);
    let why = format!(
        "run {run} is a subagent's, which joins only under its main run's join; name its \
         harness session's main run, {SESSION}\n"
    );
    assert!(err.ends_with(&why), "{err}");
    let subagent = ["refused: a subagent joins only under its main run's join"];
    assert_eq!(refused_details(&s.p), subagent);
    assert!(s.asks().is_empty());
}

/// A name a terminal would act on, and as a person reads it (SEC-06).
const HOSTILE: &str = "a\u{1b}[2J\nb\u{202e}";
const SHOWN: &str = "a<U+001B>[2J<U+000A>b<U+202E>";

#[test]
fn an_ask_shows_what_a_terminal_acts_on_in_a_subagents_name_as_placeholders() {
    let s = served_run(None);
    s.serve_subagent(HOSTILE);
    s.restart();

    let (_, out, _) = s.join(&[SESSION, &s.room], true);
    let (_, json, _) = s.join(&[SESSION, &s.room, "--json"], true);

    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[1..], [not_held(SHOWN).as_str(), COVERED]);
    let want = [entry(HOSTILE, None, false)];
    assert_eq!(as_json(&json)["subagents"], json!(want), "as recorded");
}

#[test]
fn a_subagents_line_shows_its_name_with_placeholders_whatever_it_says() {
    let seat = SeatId::derive(&RoomId::parse(&"0".repeat(64)).unwrap(), &[1; 32]);
    for (seat, key_held) in [(Some(seat), true), (None, true), (None, false)] {
        let run = HOSTILE.to_owned();
        let text = Subagent {
            run,
            seat,
            key_held,
        }
        .text();

        let start = format!("  subagent {SHOWN} ");
        assert!(text.starts_with(&start), "{text:?}");
    }
}

#[test]
fn an_ask_shows_a_run_it_refuses_with_placeholders() {
    let s = served_run(None);
    let ingested = s.store().ingested_runs().unwrap().remove(0);
    let agent_id = Some("a1".to_owned());
    for (n, agent_id) in [(1, None), (2, agent_id)] {
        let run = IngestedRun {
            writer: WriterId::derive(&[n; 32]),
            harness_session: format!("{HOSTILE}{n}"),
            agent_id,
            ..ingested.clone()
        };
        s.store().add_run(&run).unwrap();
    }
    let cases = [
        (HOSTILE.to_owned(), format!("no run \"{SHOWN}\" is in")),
        (format!("{HOSTILE}1"), format!("of run {SHOWN}1, so none")),
        (
            format!("{HOSTILE}2/a1"),
            format!("run {SHOWN}2/a1 is a subagent's"),
        ),
        (
            format!("{HOSTILE}2/a1"),
            format!("harness session's main run, {SHOWN}2\n"),
        ),
    ];

    for (run, why) in cases {
        let (code, _, err) = s.join(&[&run, &s.room], true);

        assert_eq!(code, EXIT_FAILURE);
        assert!(err.contains(&why), "{err:?}");
    }
}

#[test]
fn the_first_line_shows_the_run_asked_for_with_placeholders() {
    let seat = SeatId::derive(&RoomId::parse(&"0".repeat(64)).unwrap(), &[1; 32]);
    let act = Address::new(WriterId::derive(&[1; 32]), Seq::FIRST);
    let asked = Join {
        run: HOSTILE.to_owned(),
        room: "0".repeat(64),
        as_json: false,
    };
    for (seat, act) in [(Some(seat), None), (Some(seat), Some(act)), (None, None)] {
        let subagents = Vec::new();
        let found = Found { seat, subagents };

        let line = Outcome { act, found }.first_line(&asked);

        assert!(line.contains(&format!("run {SHOWN} ")), "{line:?}");
        assert!(!line.contains(char::is_control), "{line:?}");
    }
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

#[test]
fn an_ask_fails_and_is_not_recorded_when_the_records_runs_cannot_be_read() {
    let s = served_run(None);
    let conn = rusqlite::Connection::open(home(&s.p).store()).unwrap();
    conn.execute("UPDATE ingested_runs SET writer = 'x'", [])
        .unwrap();

    let (code, out, err) = s.join(&[SESSION, &s.room], true);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.starts_with("parinn run join: "), "{err}");
    assert!(err.contains("the store is corrupt"), "{err}");
    assert_eq!(s.asks(), []);
}
