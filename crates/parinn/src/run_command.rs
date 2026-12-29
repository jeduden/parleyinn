//! `parinn run join` (§9.5): the principal's ask for one of its runs to
//! join a room (LANE-23), a widening principal act in this node's device
//! seat in that room (OWN-02). It refuses unless its standard input and
//! output are a terminal (OWN-12).
//!
//! The command joins no run itself: the MCP server of the run's harness
//! session holds the key of the run's run seat, and records the join once
//! it finds the ask. The command waits a moment for that, then prints the
//! seat the run joined with, or that it has not joined yet.

use std::io::Write;
use std::num::NonZeroUsize;
use std::time::Duration;

use administration::AdminError;
use administration::act::Act;
use administration::join;
use audit::entry::{Counter, Kind, Occurrence};
use record::id::{Address, RoomId, SeatId, WriterId};
use serde_json::json;
use store::IngestedRun;

use crate::act::{Taking, at_terminal, refused};
use crate::{Context, EXIT_OK, EXIT_USAGE, capture, failed, logged, written};

const OP: &str = "run join";

/// How the command waits for the join: at most `looks` looks at the
/// record, a `pause` before each but the first.
struct Wait<'a> {
    looks: u32,
    pause: &'a dyn Fn(),
}

/// How many looks the command takes, and the pause between two: the
/// run's MCP server looks for an ask ten times a second.
const LOOKS: u32 = 51;
const PAUSE: Duration = Duration::from_millis(100);

/// A wait that ended with no join: the ask stands, and its server may
/// still take it up (I6).
const TIMED_OUT: Occurrence = Occurrence::Degraded {
    kind: Kind::TimedOut,
    counter: Counter::JoinRefused,
    operation: OP,
    detail: "the run's MCP server recorded no join while the ask waited",
};

/// What a wait that ended with no join on its ask is audited as where the
/// record has `count` joins it leaves out ([`join::LeftOut`]).
const fn left_out_joins(count: NonZeroUsize) -> Occurrence<'static> {
    Occurrence::Counted {
        kind: Kind::Failed,
        counter: Counter::JoinRefused,
        operation: OP,
        count,
        detail: LEFT_OUT,
    }
}

const LEFT_OUT: &str = "joins in the record that could not be read, name no ask of this node's principal or are of a seat its device key did not certify, and no join on this ask was found";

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
            let line = match parsed.as_json {
                true => outcome.json(&parsed),
                false => outcome.text(&parsed),
            };
            written(writeln!(stdout, "{line}"), stderr).max(code)
        }
        Err(code) => code,
    }
}

/// What the command did.
enum Outcome {
    /// The run had a seat in the room: no ask was taken.
    Already(SeatId),
    /// The ask at `act` was taken; the run joined with `seat`, or has not
    /// joined yet.
    Asked { act: Address, seat: Option<SeatId> },
}

impl Outcome {
    /// What a person reads of it.
    fn text(&self, asked: &Join) -> String {
        let Join { run, room, .. } = asked;
        let covers = format!(
            "this ask covers {}: the run's events on them then go to that room",
            join::COVERS
        );
        match self {
            Self::Already(seat) => {
                format!("run {run} already has a seat in room {room}, run seat {seat}")
            }
            Self::Asked {
                seat: Some(seat), ..
            } => format!(
                "run {run} joined room {room} as run seat {seat}, with the contributor role\n{covers}"
            ),
            Self::Asked { seat: None, .. } => format!(
                "your ask is recorded, but run {run} has not joined room {room} yet: it joins \
                 once its harness session's MCP server takes up your ask; if that server stops \
                 first, ask again\n{covers}"
            ),
        }
    }

    /// The JSON form of it.
    fn json(&self, asked: &Join) -> String {
        let mut out = json!({"run": asked.run, "room": asked.room, "act": null});
        match self {
            Self::Already(seat) => out["seat"] = json!(seat.to_string()),
            Self::Asked { act, seat } => {
                out["act"] = json!(act.to_string());
                out["seat"] = json!(seat.map(|s| s.to_string()));
                out["covers"] = json!(join::COVERS);
            }
        }

        out.to_string()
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
    personal_room_seat: SeatId,
}

/// Takes the ask, once what it names is checked, and waits for the run to
/// join. With what that came to it gives the exit code: a failure when the
/// audit log took no note of the ask, which stands (OPS-07).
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
    let look = |taking: &Taking| {
        let (room, seat) = (named.room, named.personal_room_seat);
        join::joined_seat(&taking.store, taking.node.this(), room, seat)
    };
    let (seat, mut left_out) = look(&taking).map_err(|e| failed(OP, &e, stderr))?;
    if let Some(seat) = seat {
        return Ok((Outcome::Already(seat.seat), EXIT_OK));
    }
    let act = Act::JoinAsk {
        room: named.room,
        personal_room_seat: named.personal_room_seat,
    };
    let act = taking.take_in(ctx, OP, named.device_seat, &act, stderr)?;
    let code = taking.all_noted().err().unwrap_or(EXIT_OK);
    for n in 0..wait.looks {
        if n > 0 {
            (wait.pause)();
        }
        let seat;
        (seat, left_out) = look(&taking).map_err(|e| failed(OP, &e, stderr))?;
        if let Some(seat) = seat {
            let seat = Some(seat.seat);
            return Ok((Outcome::Asked { act, seat }, code));
        }
    }
    for join in &left_out {
        tracing::warn!(why = %join, "leave a run's join out");
    }
    let came_to = NonZeroUsize::new(left_out.len()).map_or(TIMED_OUT, left_out_joins);
    logged("audit an ask's wait", ctx.audit(&came_to));

    Ok((Outcome::Asked { act, seat: None }, code))
}

/// What `asked` names: a room this node has a device seat in, other than
/// the personal one, and a main agent's run with a run seat whose key a
/// running MCP server holds, as only that server can record the join.
fn checked(taking: &Taking, asked: &Join) -> Result<Named, No> {
    let (room, device_seat) = room(taking, &asked.room)?;
    let mut rows = taking.store.ingested_runs().map_err(AdminError::from)?;
    rows.retain(|r| r.run_name() == asked.run);
    if rows.is_empty() {
        return Err(No::Refused {
            detail: "refused: no such run in the record",
            why: format!("no run {:?} is in the record of this node", asked.run),
        });
    }
    if rows.iter().any(|r| r.agent_id.is_some()) {
        return Err(No::Refused {
            detail: "refused: a subagent joins only under its parent's join",
            why: format!("run {} is a subagent's; name a main agent's run", asked.run),
        });
    }
    let (held, unread) = served_run_seat(taking, &rows)?;
    let Some(personal_room_seat) = held else {
        let (detail, cause) = match unread {
            0 => (
                "refused: no running MCP server holds the key of a run seat of that run",
                format!(
                    "no running MCP server holds the key of a run seat of run {}, so none could record its join",
                    asked.run
                ),
            ),
            _ => (
                "refused: a running MCP server's start marker names a run seat by a writer id that does not read, and no other it names is of that run",
                format!(
                    "no running MCP server is known to hold the key of a run seat of run {}, as a start marker names one by a writer id that does not read",
                    asked.run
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
        personal_room_seat,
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
) -> Result<(Option<SeatId>, usize), AdminError> {
    let (held, unread) = capture::held_run_seats(&taking.home);
    let mut writers: Vec<WriterId> = rows.iter().map(|row| row.writer).collect();
    writers.retain(|writer| held.contains(writer));

    let newest = join::newest_personal_room_seat(&taking.store, taking.node.this(), &writers)?;

    Ok((newest, unread))
}

#[cfg(test)]
mod tests;
