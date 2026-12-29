use std::cell::{Cell, RefCell};
use std::fs::File;
use std::path::{Path, PathBuf};

use administration::act::Recorded;
use administration::home::Home;
use administration::join::JoinedSeat;
use administration::node::Node;
use administration::pin;
use ingest::live::{RunSeats, ingest_live};
use key::random::OsEntropy;
use record::id::{SeatId, Seq};
use redaction::Redactor;
use serde_json::{Value, json};
use store::Store;
use testkit::TempDir;

use super::*;
use crate::tests::{DEV, Process, audited, break_the_audit_log};
use crate::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};

pub(super) const SESSION: &str = "5e55a0de-0000-4000-8000-0000000000e1";

/// A line of a transcript.
const LINE: &str = "{\"type\":\"atis-latch\",\"atis\":\"\"}\n";

/// A run whose MCP server is the test itself: it holds the key of the
/// run's run seat and of its subagents' it serves, and the lock of the
/// start marker naming the run's transcript and those run seats.
pub(super) struct Served {
    pub(super) p: Process,
    pub(super) seats: RefCell<RunSeats>,
    pub(super) room: String,
    marker: RefCell<File>,
}

/// The transcript of the main run of [`SESSION`], or of its subagent.
pub(super) fn transcript(dir: &TempDir, subagent: Option<&str>) -> PathBuf {
    transcript_in(dir, SESSION, subagent)
}

/// The transcript of the main run of the harness session `session`, or of
/// its subagent, one [`LINE`] longer at each call.
pub(super) fn transcript_in(dir: &TempDir, session: &str, subagent: Option<&str>) -> PathBuf {
    let project = dir.path().join(".claude/projects/-w-my-app");
    let path = match subagent {
        None => project.join(format!("{session}.jsonl")),
        Some(id) => project
            .join(session)
            .join("subagents")
            .join(format!("agent-{id}.jsonl")),
    };
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let before = match std::fs::read_to_string(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        read => read.unwrap(),
    };
    std::fs::write(&path, before + LINE).unwrap();

    path
}

/// Ingests the transcript at `path` as the MCP server does that holds the
/// keys of `seats`.
pub(super) fn ingest_into(p: &Process, path: &Path, seats: &mut RunSeats) {
    ingest_live(
        &home(p),
        path,
        &Redactor::new(&[]).unwrap().0,
        &ingest::Inputs::default(),
        seats,
        None,
        &mut OsEntropy,
        &|| false,
    )
    .unwrap()
    .unwrap();
}

pub(super) fn home(p: &Process) -> Home {
    Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap()
}

/// Where the start marker of the MCP server the test stands in for lies.
fn marker_of(p: &Process) -> PathBuf {
    marker_named(p, "00")
}

pub(super) fn marker_named(p: &Process, name: &str) -> PathBuf {
    p.parinn_home().join("mcp").join(format!("{name}.marker"))
}

/// Leaves in `p`'s home the start marker of an MCP server that ingests
/// `path` and holds the keys of `seats`, in place of any left before.
/// The file holds its lock, as a running server's does.
fn leave_marker(p: &Process, path: &Path, seats: &RunSeats) -> File {
    leave_marker_at(marker_of(p), path, seats)
}

/// [`leave_marker`], the start marker lying at `marker`.
pub(super) fn leave_marker_at(marker: PathBuf, path: &Path, seats: &RunSeats) -> File {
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
pub(super) fn served_run(subagent: Option<&str>) -> Served {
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
    pub(super) fn store(&self) -> Store {
        Store::open(&home(&self.p).store()).unwrap()
    }

    pub(super) fn node(&self) -> Node {
        Node::find(&home(&self.p), &self.store()).unwrap()
    }

    /// The asks the record holds.
    pub(super) fn asks(&self) -> Vec<Recorded> {
        let acts = pin::acts(&self.store(), &self.node()).unwrap();

        acts.into_iter().filter(|a| a.name == join::ASK).collect()
    }

    /// Has the server ingest a new line of the subagent `agent`, so it
    /// holds the key of a run seat of it, which its start marker names.
    pub(super) fn serve_subagent(&self, agent: &str) {
        let path = transcript(&self.p.dir, Some(agent));
        let mut seats = self.seats.borrow_mut();
        ingest_into(&self.p, &path, &mut seats);
        self.marker.replace(leave_marker(&self.p, &path, &seats));
    }

    /// Puts a new server in place of the one that ran, which holds the key
    /// of a new run seat of the main run alone.
    pub(super) fn restart(&self) {
        let path = transcript(&self.p.dir, None);
        let mut seats = RunSeats::default();
        ingest_into(&self.p, &path, &mut seats);
        self.marker.replace(leave_marker(&self.p, &path, &seats));
        self.seats.replace(seats);
    }

    /// Damages the line of the server's start marker that names the run
    /// seat of the subagent `agent`, so it names no writer.
    pub(super) fn damage_marker_line(&self, agent: &str) {
        let runs = self.seats.borrow().runs().into_iter();
        let mut of_run = runs.filter(|(run, _)| run.agent_id.as_deref() == Some(agent));
        let line = format!("run-seat writer {}", of_run.next().unwrap().1);
        let named = std::fs::read_to_string(marker_of(&self.p)).unwrap();
        assert!(named.contains(&line), "{named}");
        let damaged = named.replace(&line, "run-seat writer x");
        std::fs::write(marker_of(&self.p), damaged).unwrap();
    }

    /// Takes up every ask, and joins the subagents under their main run's
    /// join, as the run's MCP server does.
    pub(super) fn take_up(&self) {
        self.take_up_but(None);
    }

    /// [`take_up`](Self::take_up), the subagent `left` not joined yet.
    pub(super) fn take_up_but(&self, left: Option<&str>) {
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

    pub(super) fn take_up_asks(&self) {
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
    pub(super) fn join(&self, args: &[&str], answers: bool) -> (u8, String, String) {
        let pause = || {
            if answers {
                self.take_up();
            }
        };

        self.join_pausing(args, &pause)
    }

    /// Runs `parinn run join` with `args`, `pause` run between its two
    /// looks.
    pub(super) fn join_pausing(&self, args: &[&str], pause: &dyn Fn()) -> (u8, String, String) {
        self.join_waiting(args, &Wait { looks: 2, pause })
    }

    /// Runs `parinn run join` with `args`, waiting as `wait` allows.
    fn join_waiting(&self, args: &[&str], wait: &Wait) -> (u8, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let args = ["join"].iter().chain(args).map(|a| (*a).to_owned());
        let code = self
            .p
            .with_context(&DEV, |ctx| run_with(args, ctx, wait, &mut out, &mut err));

        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    /// The seats the run joined with, and the run seat in the personal
    /// room its server holds.
    pub(super) fn joined(&self) -> (Vec<JoinedSeat>, SeatId) {
        self.joined_by(None)
    }

    /// The seat the subagent `agent` joined with, by the run seat its
    /// server holds.
    pub(super) fn subagents_seat(&self, agent: &str) -> SeatId {
        let (joined, _) = self.joined_by(Some(agent));
        assert_eq!(joined.len(), 1, "{agent}");

        joined[0].seat
    }

    /// Damages the join of the main run, or of the subagent `agent`, so it
    /// cannot be read back.
    pub(super) fn damage_join(&self, agent: Option<&str>) {
        let writer = self.joined_by(agent).0[0].writer;
        self.execute(&format!(
            "UPDATE events SET content = '{{' WHERE writer = '{writer}' AND seq = 1"
        ));
    }

    /// Runs `sql` on the store.
    pub(super) fn execute(&self, sql: &str) {
        let conn = rusqlite::Connection::open(home(&self.p).store()).unwrap();
        conn.execute_batch(sql).unwrap();
    }

    pub(super) fn joined_by(&self, agent: Option<&str>) -> (Vec<JoinedSeat>, SeatId) {
        let store = self.store();
        let runs = self.seats.borrow().runs().into_iter();
        let mut of_run = runs.filter(|(run, _)| run.agent_id.as_deref() == agent);
        let writer = of_run.next().unwrap().1;
        let seat = store.seat(writer).unwrap().unwrap().seat;
        let (found, _) = join::joined_seats(&store, self.node().this(), &[seat].into()).unwrap();

        (found, seat)
    }
}

/// The last line of an ask that was taken.
pub(super) const COVERED: &str = "this ask covers every subagent of the run's harness session, later ones \
     included, and the branches the room names later by branch links: the events of the run and \
     of its subagents on those branches then go to that room";

/// What a wait that ended with a join missing is audited as.
pub(super) const WAITED: [&str; 3] = [
    "timed-out",
    "run join",
    "the run's MCP server did not record the join of the run and of each subagent whose run-seat \
     key it holds, or may hold, while the ask waited",
];

/// [`WAITED`], beside what else a listing is audited as.
pub(super) fn waited() -> [String; 3] {
    WAITED.map(str::to_owned)
}

/// What `count` run seats the server's start marker names by no writer are
/// audited as.
pub(super) fn unread(count: usize) -> [String; 3] {
    ["failed", OP, &format!("{count} {UNREAD}")].map(str::to_owned)
}

/// What `count` joins left out of a listing are audited as.
pub(super) fn left_out(count: usize) -> [String; 3] {
    ["failed", OP, &format!("{count} {LEFT_OUT}")].map(str::to_owned)
}

/// What a person reads of such a join.
pub(super) const UNREAD_WARNING: &str = "parinn run join: a join in the record cannot be read \
                                         back, so a run listed without a seat may have one; run \
                                         parinn verify\n";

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
pub(super) fn joins_refused(p: &Process) -> Vec<[String; 3]> {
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
fn an_ask_stops_waiting_once_every_join_is_there() {
    let s = served_run(None);
    let pauses = Cell::new(0);
    let pause = || {
        pauses.set(pauses.get() + 1);
        if pauses.get() == 1 {
            s.take_up();
        }
    };

    let wait = Wait {
        looks: 5,
        pause: &pause,
    };
    let (code, out, err) = s.join_waiting(&[SESSION, &s.room], &wait);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(pauses.get(), 1, "no pause after the join is there");
    let seat = s.joined().0[0].seat;
    assert!(out.contains(&format!("as run seat {seat}, ")), "{out}");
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

/// OPS-07: the ask stands, so the run joins and the command says so, and
/// fails naming the act.
#[test]
fn an_ask_the_audit_log_takes_no_note_of_still_joins_the_run_and_fails() {
    let s = served_run(None);
    break_the_audit_log(&s.p);

    let (code, out, err) = s.join(&[SESSION, &s.room], true);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        out.starts_with(&format!("run {SESSION} joined room ")),
        "{out}"
    );
    let act = &s.asks()[0];
    let said = format!(
        "parinn run join: the act is recorded at {}, but the audit log took no note of it: ",
        Address::new(act.writer, act.seq)
    );
    assert!(err.starts_with(&said), "{err}");
}

#[test]
fn an_ask_is_noted_in_the_audit_log() {
    let s = served_run(None);

    s.join(&[SESSION, &s.room], true);

    let acts = audited(&s.p)
        .into_iter()
        .filter(|e| e.kind == audit::entry::PRINCIPAL_ACT);
    let noted: Vec<_> = acts.map(|e| (e.operation, e.detail)).collect();
    let ask = ("run join".to_owned(), "join of a run asked for".to_owned());
    assert_eq!(noted.last(), Some(&ask));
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

/// I6: the refusal's audit entry says that the start marker may have named
/// the run's own run seat.
#[test]
fn a_run_whose_server_s_start_marker_does_not_read_is_refused_with_that_cause() {
    let s = served_run(None);
    let named = std::fs::read_to_string(marker_of(&s.p)).unwrap();
    let damaged = named.replace("run-seat writer ", "run-seat writer x");
    assert_ne!(damaged, named);
    std::fs::write(marker_of(&s.p), damaged).unwrap();

    let (code, _, err) = s.join(&[SESSION, &s.room], true);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("a start marker names one by a writer id that does not read"),
        "{err}"
    );
    let cause = "refused: a running MCP server's start marker names a run seat by a writer id \
                 that does not read, and no other it names is of that run";
    assert_eq!(refused_details(&s.p), [cause]);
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
pub(super) const HOSTILE: &str = "a\u{1b}[2J\nb\u{202e}";
pub(super) const SHOWN: &str = "a<U+001B>[2J<U+000A>b<U+202E>";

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
        assert!(!err.contains(acted_on), "{err:?}");
    }
}

/// Whether a terminal acts on `c`, other than by ending a line.
pub(super) fn acted_on(c: char) -> bool {
    c != '\n' && (c.is_control() || c == '\u{202e}')
}

#[test]
fn an_ask_refused_for_a_start_marker_shows_its_run_with_placeholders() {
    let s = served_run(None);
    let ingested = s.store().ingested_runs().unwrap().remove(0);
    let run = IngestedRun {
        writer: WriterId::derive(&[1; 32]),
        harness_session: HOSTILE.to_owned(),
        ..ingested
    };
    s.store().add_run(&run).unwrap();
    s.serve_subagent("a1");
    s.damage_marker_line("a1");

    let (code, _, err) = s.join(&[HOSTILE, &s.room], true);

    assert_eq!(code, EXIT_FAILURE);
    let why = format!("of run {SHOWN}, as a start marker names one by a writer id");
    assert!(err.contains(&why), "{err:?}");
    assert!(!err.contains(acted_on), "{err:?}");
}

#[test]
fn the_run_asked_for_is_shown_with_placeholders_and_escaped_in_json() {
    let seat = SeatId::derive(&RoomId::parse(&"0".repeat(64)).unwrap(), &[1; 32]);
    let act = Address::new(WriterId::derive(&[1; 32]), Seq::FIRST);
    let asked = Join {
        run: HOSTILE.to_owned(),
        room: "0".repeat(64),
        as_json: false,
    };
    for (seat, act) in [(Some(seat), None), (Some(seat), Some(act)), (None, None)] {
        let subagents = Vec::new();
        let left_out = Vec::new();
        let found = Found {
            seat,
            subagents,
            room: RoomId::parse(&asked.room).unwrap(),
            left_out,
            unread_run_seats: 0,
        };

        let outcome = Outcome { act, found };
        let (line, json) = (outcome.first_line(&asked), outcome.json(&asked));

        assert!(line.contains(&format!("run {SHOWN} ")), "{line:?}");
        assert!(!line.contains(char::is_control), "{line:?}");
        assert!(!json.contains(acted_on), "{json:?}");
        let read: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(read["run"], HOSTILE, "as recorded");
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
    s.execute(
        "CREATE TRIGGER refuse BEFORE INSERT ON events WHEN NEW.kind = 'principal_act' \
         BEGIN SELECT RAISE(ABORT, 'refused by the test'); END;",
    );
    let (code, out, err) = s.join(&[SESSION, &s.room], true);
    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("refused by the test"), "{err}");
}

#[test]
fn an_ask_fails_and_is_not_recorded_when_the_records_runs_cannot_be_read() {
    let s = served_run(None);
    s.execute("UPDATE ingested_runs SET writer = 'x'");

    let (code, out, err) = s.join(&[SESSION, &s.room], true);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.starts_with("parinn run join: "), "{err}");
    assert!(err.contains("the store is corrupt"), "{err}");
    assert_eq!(s.asks(), []);
}

#[test]
fn an_ask_warns_once_of_a_main_runs_join_that_cannot_be_read_back() {
    let s = served_run(None);
    let pause = || {
        s.take_up();
        s.damage_join(None);
    };

    let (code, out, err) = s.join_pausing(&[SESSION, &s.room], &pause);

    assert_eq!((code, err.as_str()), (EXIT_OK, UNREAD_WARNING));
    assert!(out.starts_with("your ask is recorded, but run "), "{out}");
    assert_eq!(joins_refused(&s.p), [left_out(1), waited()]);
}

#[test]
fn a_look_that_fails_after_the_ask_says_that_the_ask_is_recorded() {
    let s = served_run(None);
    let pause = || s.execute("UPDATE ingested_runs SET writer = 'x'");

    let (code, out, err) = s.join_pausing(&[SESSION, &s.room], &pause);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    let recorded = format!(
        "parinn run join: your ask is recorded, but whether run {SESSION} joined cannot be read: "
    );
    assert!(err.starts_with(&recorded), "{err}");
    assert!(err.contains("the store is corrupt"), "{err}");
    assert_eq!(s.asks().len(), 1);
}

/// I6: a join left out while the ask waited may be this run's, and the wait
/// timed out all the same: two unlike failures, each with its own entry.
#[test]
fn a_wait_that_ends_with_a_join_left_out_audits_both() {
    let s = served_run(None);
    let (code, ..) = s.join(&[SESSION, &s.room], true);
    assert_eq!(code, EXIT_OK);
    let damage = "UPDATE events SET content = '{' WHERE kind = 'join'";
    let conn = rusqlite::Connection::open(home(&s.p).store()).unwrap();
    assert_eq!(conn.execute(damage, []).unwrap(), 1);

    let (_, out, _) = s.join(&[SESSION, &s.room], false);

    assert!(out.contains(" has not joined room "), "{out}");
    assert_eq!(joins_refused(&s.p), [left_out(1), waited()]);
}

/// I6: the seat of a join that cannot be read back counts as a run's own,
/// and the principal is told so where the open residual risks are shown.
#[test]
fn risk_acceptance_show_tells_the_joins_that_cannot_be_read_back() {
    let s = served_run(None);
    s.join(&[SESSION, &s.room], true);
    let shown = |json: &[&str]| {
        let args = [&["risk-acceptance", "show"], json].concat();
        s.p.invoke(&args, &DEV).1
    };
    assert!(!shown(&[]).contains("read back"));
    let damage = "UPDATE events SET content = '{' WHERE kind = 'join'";
    let conn = rusqlite::Connection::open(home(&s.p).store()).unwrap();
    assert_eq!(conn.execute(damage, []).unwrap(), 1);

    let said = shown(&[]);

    assert!(
        said.contains("joins that cannot be read back, the seat of each counted as a run: 1;"),
        "{said}"
    );
    let told: Value = serde_json::from_str(&shown(&["--json"])).unwrap();
    assert_eq!(told["unreadable_joins"], 1);
    assert_eq!(told["runs"].as_array().unwrap().len(), 2);
}
