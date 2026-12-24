//! `parinn run join` (§9.5): the principal's ask for one of its runs to
//! join a room (LANE-23), a widening principal act in this node's device
//! seat in that room (OWN-02). It refuses unless its standard input and
//! output are a terminal (OWN-12).
//!
//! The command joins no run itself: the MCP server of the run's harness
//! session holds the key of the run's run seat, and records the join once
//! it finds the ask. It joins each subagent whose run-seat key it holds
//! under that join, with no further ask. The command waits a moment for
//! all of them, then prints the seat the run joined with, or that it has
//! not joined yet, and lists each subagent of that harness session with
//! its seat in the room, or why it has none (§9.5). A transcript names
//! those runs, so what a person reads shows a character a terminal acts
//! on in a run's name as a placeholder (SEC-06).

use std::collections::BTreeMap;
use std::io::Write;
use std::time::Duration;

use administration::AdminError;
use administration::act::Act;
use administration::home::Home;
use administration::join;
use audit::entry::{Counter, Kind, Occurrence};
use record::id::{Address, RoomId, SeatId, WriterId};
use serde_json::{Value, json};
use store::{IngestedRun, StoredSeat};

use crate::act::{Taking, at_terminal, refused};
use crate::event::inline;
use crate::{Context, EXIT_USAGE, capture, failed, logged, written};

const OP: &str = "run join";

/// How the command waits for the joins: at most `looks` looks at the
/// record, a `pause` before each but the first.
struct Wait<'a> {
    looks: u32,
    pause: &'a dyn Fn(),
}

/// How many looks the command takes, and the pause between two: the
/// run's MCP server looks for an ask ten times a second.
const LOOKS: u32 = 51;
const PAUSE: Duration = Duration::from_millis(100);

/// A wait that ended with a join missing: the ask stands, and its server
/// may still record it (I6).
const TIMED_OUT: Occurrence = Occurrence::Degraded {
    kind: Kind::TimedOut,
    counter: Counter::JoinRefused,
    operation: OP,
    detail: "the run's MCP server did not record the join of the run and of each subagent whose \
             run-seat key it holds while the ask waited",
};

/// What `parinn run join` was asked.
#[derive(Debug)]
struct Join {
    run: String,
    room: String,
    as_json: bool,
}

/// Reads the arguments of `parinn run join`: `--json`, the run and the
/// room.
fn parse_join(args: impl Iterator<Item = String>) -> Result<Join, String> {
    let mut named = Vec::new();
    let mut as_json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => as_json = true,
            flag if flag.starts_with("--") => return Err(format!("unknown flag {flag:?}")),
            _ => named.push(arg),
        }
    }
    let [run, room]: [String; 2] = named
        .try_into()
        .map_err(|_| "want a run and a room id".to_owned())?;

    Ok(Join { run, room, as_json })
}

/// `parinn run`.
pub(crate) fn run(
    args: impl Iterator<Item = String>,
    ctx: &Context,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let wait = Wait {
        looks: LOOKS,
        pause: &|| std::thread::sleep(PAUSE),
    };

    run_with(args, ctx, &wait, stdout, stderr)
}

/// [`run`], waiting for a join as `wait` says.
fn run_with(
    mut args: impl Iterator<Item = String>,
    ctx: &Context,
    wait: &Wait,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    if args.next().as_deref() != Some("join") {
        let _ = writeln!(stderr, "parinn run: want join");
        return EXIT_USAGE;
    }
    let parsed = match parse_join(args) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(stderr, "parinn {OP}: {e}");
            return EXIT_USAGE;
        }
    };
    if let Err(code) = at_terminal(ctx, OP, stderr) {
        return code;
    }

    match ask(ctx, &parsed, wait, stderr) {
        Ok(outcome) => {
            let line = match parsed.as_json {
                true => outcome.json(&parsed),
                false => outcome.text(&parsed),
            };
            written(writeln!(stdout, "{line}"), stderr)
        }
        Err(code) => code,
    }
}

/// What the command did, and what its last look found.
struct Outcome {
    /// Where the record holds the ask; none when the run had a seat in
    /// the room, so no ask was taken.
    act: Option<Address>,
    found: Found,
}

impl Outcome {
    /// What a person reads of it.
    fn text(&self, asked: &Join) -> String {
        let subagents = self.found.subagents.iter().map(Subagent::text);
        let covers = format!(
            "this ask covers {}: their events on those branches then go to that room",
            join::COVERS
        );
        let mut lines = vec![self.first_line(asked)];
        lines.extend(subagents);
        lines.extend(self.act.map(|_| covers));

        lines.join("\n")
    }

    /// Whether the run has a seat in the room.
    fn first_line(&self, asked: &Join) -> String {
        let (run, room) = (inline(&asked.run), &asked.room);
        match (self.found.seat, self.act) {
            (Some(seat), None) => {
                format!("run {run} already has a seat in room {room}, run seat {seat}")
            }
            (Some(seat), Some(_)) => format!(
                "run {run} joined room {room} as run seat {seat}, with the contributor role"
            ),
            (None, _) => format!(
                "your ask is recorded, but run {run} has not joined room {room} yet: it joins \
                 once its harness session's MCP server takes up your ask; if that server stops \
                 first, ask again"
            ),
        }
    }

    /// The JSON form of it.
    fn json(&self, asked: &Join) -> String {
        let subagents: Vec<Value> = self.found.subagents.iter().map(Subagent::json).collect();
        let mut out = json!({
            "run": asked.run,
            "room": asked.room,
            "act": self.act.map(|act| act.to_string()),
            "seat": self.found.seat.map(|seat| seat.to_string()),
            "subagents": subagents,
        });
        if self.act.is_some() {
            out["covers"] = json!(join::COVERS);
        }

        out.to_string()
    }
}

/// What one look at the record finds of a run and the subagents of its
/// harness session.
struct Found {
    /// The run's seat in the room.
    seat: Option<SeatId>,
    /// Every subagent the record holds of that harness session, by run
    /// name.
    subagents: Vec<Subagent>,
}

impl Found {
    /// Looks for the seats in the room `named` names of its run seat's
    /// run, the main run of `harness_session`, and of that harness
    /// session's subagents, reading the record's joins once.
    fn look(taking: &Taking, harness_session: &str, named: &Named) -> Result<Self, AdminError> {
        let (store, node) = (&taking.store, taking.node.this());
        let runs = subagents_run_seats(taking, harness_session, named.run_seat.writer)?;
        let own = named.run_seat.seat;
        let of_subagents = runs.values().flatten().map(|run_seat| run_seat.seat);
        let personal_room_seats = of_subagents.chain([own]).collect();
        let (joined, _) = join::readable_joined_seats(store, node, &personal_room_seats)?;
        let in_room = |seat: SeatId| {
            let mut joined = joined.iter().filter(|j| j.room == named.room);
            joined
                .find(|j| j.personal_room_seat == seat)
                .map(|j| j.seat)
        };
        let subagents = runs.into_iter();

        Ok(Self {
            seat: in_room(own),
            subagents: subagents
                .map(|(run, seats)| Subagent::new(run, &seats, &in_room))
                .collect(),
        })
    }

    /// Whether no join the run's MCP server records under the ask is
    /// missing: the run's, and that of each subagent whose run-seat key
    /// it holds.
    fn is_complete(&self) -> bool {
        self.seat.is_some()
            && self
                .subagents
                .iter()
                .all(|s| s.seat.is_some() || !s.key_held)
    }
}

/// A run seat of a subagent in the personal room, and whether the main
/// run's MCP server holds its key.
struct RunSeat {
    seat: SeatId,
    key_held: bool,
}

/// The run seats of each subagent the record holds of `harness_session`,
/// by run name, in the order they were kept. `main` is the writer of the
/// main run's run seat, which its MCP server holds the key of.
fn subagents_run_seats(
    taking: &Taking,
    harness_session: &str,
    main: WriterId,
) -> Result<BTreeMap<String, Vec<RunSeat>>, AdminError> {
    let (store, node) = (&taking.store, taking.node.this());
    let mut runs: BTreeMap<String, Vec<RunSeat>> = BTreeMap::new();
    let rows = store.runs_of(harness_session)?;
    let held = held_beside(&taking.home, main);
    for row in rows.iter().filter(|row| row.agent_id.is_some()) {
        let key_held = held.contains(&row.writer);
        let seats = join::personal_room_seats(store, node, &[row.writer])?.into_iter();
        let run_seats = runs.entry(row.run_name()).or_default();
        run_seats.extend(seats.map(|seat| RunSeat { seat, key_held }));
    }

    Ok(runs)
}

/// A subagent of the run's harness session.
struct Subagent {
    /// Its run's name.
    run: String,
    /// Its seat in the room.
    seat: Option<SeatId>,
    /// Whether the main run's MCP server holds its run-seat key.
    key_held: bool,
}

impl Subagent {
    /// The subagent of the run `run` with `run_seats`, in the order they
    /// were kept, `in_room` naming the seat one of them joined the room
    /// with. Only the run seat whose key is held can still join, so its
    /// seat counts; with none held it is the newest joined.
    fn new(run: String, run_seats: &[RunSeat], in_room: &dyn Fn(SeatId) -> Option<SeatId>) -> Self {
        let held = run_seats.iter().rev().find(|s| s.key_held);
        let seat = match held {
            Some(held) => in_room(held.seat),
            None => run_seats.iter().rev().find_map(|s| in_room(s.seat)),
        };

        Self {
            run,
            seat,
            key_held: held.is_some(),
        }
    }

    /// What a person reads of it.
    fn text(&self) -> String {
        let run = inline(&self.run);
        match (self.seat, self.key_held) {
            (Some(seat), _) => format!("  subagent {run} has a seat there, run seat {seat}"),
            (None, true) => format!("  subagent {run} joins with it, but has not yet"),
            (None, false) => format!(
                "  subagent {run} has no seat there: the run's MCP server does not hold its \
                 run-seat key, so it joins once the harness continues it"
            ),
        }
    }

    /// The JSON form of it.
    fn json(&self) -> Value {
        json!({
            "run": self.run,
            "seat": self.seat.map(|seat| seat.to_string()),
            "run_seat_key_held": self.key_held,
        })
    }
}

/// Why no ask is taken.
enum No {
    /// It names no run or room it can join: audited as `detail`, said as
    /// `why`.
    Refused {
        detail: &'static str,
        why: String,
    },
    Failed(AdminError),
}

impl From<AdminError> for No {
    fn from(e: AdminError) -> Self {
        Self::Failed(e)
    }
}

/// What an ask names, once checked.
struct Named {
    room: RoomId,
    /// This node's device seat's writer in the room, which holds the ask.
    device_seat: WriterId,
    /// The run's run seat in the personal room.
    run_seat: StoredSeat,
}

/// Takes the ask, once what it names is checked, and waits for the run and
/// the subagents its MCP server joins with it.
fn ask(ctx: &Context, asked: &Join, wait: &Wait, stderr: &mut dyn Write) -> Result<Outcome, u8> {
    let mut taking = Taking::open(ctx).map_err(|e| failed(OP, &e, stderr))?;
    let named = checked(&taking, asked).map_err(|no| match no {
        No::Refused { detail, why } => refused(ctx, OP, detail, &why, stderr),
        No::Failed(e) => failed(OP, &e, stderr),
    })?;
    let look = |taking: &Taking| Found::look(taking, &asked.run, &named);
    let mut found = look(&taking).map_err(|e| failed(OP, &e, stderr))?;
    if found.seat.is_some() {
        return Ok(Outcome { act: None, found });
    }
    let act = Act::JoinAsk {
        room: named.room,
        personal_room_seat: named.run_seat.seat,
    };
    let act = Some(taking.take_in(ctx, OP, named.device_seat, &act, stderr)?);
    for n in 0..wait.looks {
        if n > 0 {
            (wait.pause)();
        }
        found = look(&taking).map_err(|e| failed(OP, &e, stderr))?;
        if found.is_complete() {
            return Ok(Outcome { act, found });
        }
    }
    logged("audit an ask's wait", ctx.audit(&TIMED_OUT));

    Ok(Outcome { act, found })
}

/// What `asked` names: a room this node has a device seat in, other than
/// the personal one, and a harness session's main run with a run seat
/// whose key a running MCP server holds, as only that server can record
/// the join.
fn checked(taking: &Taking, asked: &Join) -> Result<Named, No> {
    let (room, device_seat) = room(taking, &asked.room)?;
    let mut rows = taking.store.ingested_runs().map_err(AdminError::from)?;
    rows.retain(|r| r.run_name() == asked.run);
    if rows.is_empty() {
        return Err(No::Refused {
            detail: "refused: no such run in the record",
            why: format!(
                "no run {:?} is in the record of this node",
                inline(&asked.run)
            ),
        });
    }
    if let Some(row) = rows.iter().find(|r| r.agent_id.is_some()) {
        return Err(No::Refused {
            detail: "refused: a subagent joins only under its main run's join",
            why: format!(
                "run {} is a subagent's, which joins only under its main run's join; name its \
                 harness session's main run, {}",
                inline(&asked.run),
                inline(&row.harness_session)
            ),
        });
    }
    let Some(run_seat) = served_run_seat(taking, &rows)? else {
        return Err(No::Refused {
            detail: "refused: no running MCP server holds the key of a run seat of that run",
            why: format!(
                "no running MCP server holds the key of a run seat of run {}, so none could \
                 record its join; ask again once the run goes on in its harness session",
                inline(&asked.run)
            ),
        });
    };

    Ok(Named {
        room,
        device_seat,
        run_seat,
    })
}

/// The room `id` names, and this node's device seat's writer there.
fn room(taking: &Taking, id: &str) -> Result<(RoomId, WriterId), No> {
    if id == taking.node.personal_room().to_string() {
        return Err(No::Refused {
            detail: "refused: every run has a seat in the personal room already",
            why: "every run has a seat in your personal room from its first event; name another \
                  room"
                .to_owned(),
        });
    }
    let seats = taking.node.device_seats(&taking.store)?;
    let held = seats.into_iter().find(|(room, _)| room.to_string() == id);

    held.ok_or_else(|| No::Refused {
        detail: "refused: this node has no device seat in that room",
        why: format!("this node has no device seat in room {id:?}"),
    })
}

/// The newest run seat, of the run recorded in `rows`, whose key a running
/// MCP server holds: none when none does. A server that started again
/// ingests the run's transcript, but holds the key of a run seat of it
/// only once the run goes on.
fn served_run_seat(
    taking: &Taking,
    rows: &[IngestedRun],
) -> Result<Option<StoredSeat>, AdminError> {
    let held = capture::held_run_seats(&taking.home).concat();
    let mut writers: Vec<WriterId> = rows.iter().map(|row| row.writer).collect();
    writers.retain(|writer| held.contains(writer));

    join::newest_personal_room_seat(&taking.store, taking.node.this(), &writers)
}

/// The writers of every run seat whose key the running MCP server holds
/// that holds the one of `writer`: none once it stopped.
fn held_beside(home: &Home, writer: WriterId) -> Vec<WriterId> {
    let servers = capture::held_run_seats(home).into_iter();
    let mut of_run = servers.filter(|held| held.contains(&writer));

    of_run.next().unwrap_or_default()
}

#[cfg(test)]
mod tests;
