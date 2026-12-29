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
//! on in a run's name as a placeholder, and the JSON form as its escape
//! (SEC-06).

use std::io::Write;
use std::num::NonZeroUsize;
use std::time::Duration;

use administration::AdminError;
use administration::act::Act;
use administration::join;
use audit::entry::{Counter, Kind, Occurrence};
use record::id::{Address, RoomId, WriterId};
use serde_json::{Value, json};
use store::{IngestedRun, StoredSeat};

use crate::act::{Taking, at_terminal, refused};
use crate::event::{inline, safe_json};
use crate::{Context, EXIT_OK, EXIT_USAGE, capture, failed, logged, written};

mod subagents;
use subagents::{Found, Subagent};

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
             run-seat key it holds, or may hold, while the ask waited",
};

/// What a listing with a run without a seat in the room is audited as where
/// the record has `count` joins it leaves out ([`join::LeftOut`]).
const fn left_out_joins(count: NonZeroUsize) -> Occurrence<'static> {
    Occurrence::Counted {
        kind: Kind::Failed,
        counter: Counter::JoinRefused,
        operation: OP,
        count,
        detail: LEFT_OUT,
    }
}

const LEFT_OUT: &str = "joins in the record that could not be read, rest on no ask of this node's principal or are of a seat its device key did not certify, and a run of the harness session was found with no seat in the room";

/// What a listing with a subagent without a seat in the room, whose
/// run-seat key the run's MCP server may hold, is audited as where that
/// server's start marker names `count` run seats by no writer (I6).
const fn unread_run_seats(count: NonZeroUsize) -> Occurrence<'static> {
    Occurrence::Counted {
        kind: Kind::Failed,
        counter: Counter::JoinRefused,
        operation: OP,
        count,
        detail: UNREAD,
    }
}

const UNREAD: &str = "run seats named by a writer id that does not read in the start marker of the run's MCP server, and a subagent was found with no seat in the room whose run-seat key that server may hold";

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
        Ok((outcome, code)) => {
            report_wait(ctx, &outcome, stderr);
            let line = match parsed.as_json {
                true => outcome.json(&parsed),
                false => outcome.text(&parsed),
            };
            written(writeln!(stdout, "{line}"), stderr).max(code)
        }
        Err(code) => code,
    }
}

/// Reports to the audit log, each in an entry of its own (I6): the joins
/// left out wherever the listing has a run without a seat, as one of them
/// may be its own, each of them to the log too; the run seats the start
/// marker names by no writer, wherever one may be a listed subagent's
/// without a seat; and a wait that ended with a join missing.
fn report_wait(ctx: &Context, outcome: &Outcome, stderr: &mut dyn Write) {
    let Outcome { act, found } = outcome;
    if found.seats_all() {
        return;
    }
    let left_out = &found.left_out;
    for join in left_out {
        tracing::warn!(why = %join, "leave a run's join out");
    }
    let timed_out = act.is_some() && !found.is_complete();
    let unread = match found.may_miss_a_held_key() {
        true => found.unread_run_seats,
        false => 0,
    };
    let came_to = [
        NonZeroUsize::new(left_out.len()).map(left_out_joins),
        NonZeroUsize::new(unread).map(unread_run_seats),
        timed_out.then_some(TIMED_OUT),
    ];
    for came_to in came_to.iter().flatten() {
        logged("audit an ask's wait", ctx.audit(came_to));
    }
    if left_out.iter().any(|join| join.room() == Some(found.room)) {
        let _ = writeln!(
            stderr,
            "parinn {OP}: a join in the record cannot be read back, so a run listed without a \
             seat may have one; run parinn verify"
        );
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
            "this ask covers {}: the events of the run and of its subagents on those branches \
             then go to that room",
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

    /// The JSON form of it, safe to put on a terminal (SEC-06).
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

        safe_json(&out)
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
/// the subagents its MCP server joins with it. With what that came to it
/// gives the exit code: a failure when the audit log took no note of the
/// ask, which stands (OPS-07).
fn ask(
    ctx: &Context,
    asked: &Join,
    wait: &Wait,
    stderr: &mut dyn Write,
) -> Result<(Outcome, u8), u8> {
    let mut taking = Taking::open(ctx).map_err(|e| failed(OP, &e, stderr))?;
    let named = checked(&taking, asked).map_err(|no| match no {
        No::Refused { detail, why } => refused(ctx, OP, detail, &why, stderr),
        No::Failed(e) => failed(OP, &e, stderr),
    })?;
    let look = |taking: &Taking| Found::look(taking, &asked.run, &named);
    let found = look(&taking).map_err(|e| failed(OP, &e, stderr))?;
    if found.seat.is_some() {
        return Ok((Outcome { act: None, found }, EXIT_OK));
    }
    let act = Act::JoinAsk {
        room: named.room,
        personal_room_seat: named.run_seat.seat,
    };
    let act = Some(taking.take_in(ctx, OP, named.device_seat, &act, stderr)?);
    let code = taking.all_noted().err().unwrap_or(EXIT_OK);
    let found = last_look(wait, &|| look(&taking)).map_err(|e| {
        let run = inline(&asked.run);
        let why = format!("your ask is recorded, but whether run {run} joined cannot be read: {e}");
        failed(OP, &why, stderr)
    })?;

    Ok((Outcome { act, found }, code))
}

/// What the last `look` finds: the first that misses no join, or the last
/// `wait` allows.
fn last_look(
    wait: &Wait,
    look: &dyn Fn() -> Result<Found, AdminError>,
) -> Result<Found, AdminError> {
    let mut found = look()?;
    for _ in 1..wait.looks {
        if found.is_complete() {
            break;
        }
        (wait.pause)();
        found = look()?;
    }

    Ok(found)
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
    let (held, unread) = served_run_seat(taking, &rows)?;
    let Some(run_seat) = held else {
        let (detail, cause) = match unread {
            0 => (
                "refused: no running MCP server holds the key of a run seat of that run",
                format!(
                    "no running MCP server holds the key of a run seat of run {}, so none could record its join",
                    inline(&asked.run)
                ),
            ),
            _ => (
                "refused: a running MCP server's start marker names a run seat by a writer id that does not read, and no other it names is of that run",
                format!(
                    "no running MCP server is known to hold the key of a run seat of run {}, as a start marker names one by a writer id that does not read",
                    inline(&asked.run)
                ),
            ),
        };
        return Err(No::Refused {
            detail,
            why: format!("{cause}; ask again once the run goes on in its harness session"),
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
/// MCP server holds: none when none does. Then how many run seats the
/// servers' start markers name by a writer id that does not read. A server
/// that started again ingests the run's transcript, but holds the key of a
/// run seat of it only once the run goes on.
///
/// Which seats are the run's comes from the record alone. A start marker
/// says only which keys its server holds, as an ask covers no other run seat
/// (LANE-23): it names no run, so it is no run-to-seat table.
fn served_run_seat(
    taking: &Taking,
    rows: &[IngestedRun],
) -> Result<(Option<StoredSeat>, usize), AdminError> {
    let servers = capture::held_run_seats(&taking.home);
    let unread = servers.iter().map(|(_, unread)| unread).sum();
    let held: Vec<WriterId> = servers.into_iter().flat_map(|(held, _)| held).collect();
    let mut writers: Vec<WriterId> = rows.iter().map(|row| row.writer).collect();
    writers.retain(|writer| held.contains(writer));

    let newest = join::newest_personal_room_seat(&taking.store, taking.node.this(), &writers)?;

    Ok((newest, unread))
}

#[cfg(test)]
mod tests;
