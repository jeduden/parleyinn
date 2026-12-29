//! What `parinn run join` finds of a run and lists (§9.5): the run's seat
//! in the room, and every subagent of its harness session with its seat
//! there, or why it has none (LANE-23).

use std::collections::BTreeMap;

use administration::AdminError;
use administration::home::Home;
use administration::join::{self, LeftOut};
use record::id::{RoomId, SeatId, WriterId};
use serde_json::{Value, json};

use super::Named;
use crate::act::Taking;
use crate::capture;
use crate::event::inline;

/// What one look at the record finds of a run and the subagents of its
/// harness session.
pub(super) struct Found {
    /// The run's seat in the room.
    pub(super) seat: Option<SeatId>,
    /// Every subagent the record holds of that harness session, by run
    /// name.
    pub(super) subagents: Vec<Subagent>,
    /// The room looked at.
    pub(super) room: RoomId,
    /// Each join left out that may be one of these runs', or names one of
    /// them but adds no seat.
    pub(super) left_out: Vec<LeftOut>,
    /// How many run seats the start marker of the run's MCP server names by
    /// a writer id that does not read.
    pub(super) unread_run_seats: usize,
}

impl Found {
    /// Looks for the seats in the room `named` names of its run seat's
    /// run, the main run of `harness_session`, and of that harness
    /// session's subagents, reading the record's joins once.
    pub(super) fn look(
        taking: &Taking,
        harness_session: &str,
        named: &Named,
    ) -> Result<Self, AdminError> {
        let (store, node) = (&taking.store, taking.node.this());
        let (runs, unread_run_seats) =
            subagents_run_seats(taking, harness_session, named.run_seat.writer)?;
        let own = named.run_seat.seat;
        let of_subagents = runs.values().flatten().filter_map(|run_seat| run_seat.seat);
        let personal_room_seats = of_subagents.chain([own]).collect();
        let (joined, left_out) = join::readable_joined_seats(store, node, &personal_room_seats)?;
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
            room: named.room,
            left_out,
            unread_run_seats,
        })
    }

    /// Whether no join the run's MCP server records under the ask is
    /// missing: the run's, and that of each subagent whose run-seat key
    /// it holds, or may hold.
    pub(super) fn is_complete(&self) -> bool {
        self.seat.is_some()
            && self
                .subagents
                .iter()
                .all(|s| s.seat.is_some() || s.key_held == Some(false))
    }

    /// Whether a subagent has no seat in the room and it is not known if
    /// the run's MCP server holds its run-seat key.
    pub(super) fn may_miss_a_held_key(&self) -> bool {
        self.subagents
            .iter()
            .any(|s| s.seat.is_none() && s.key_held.is_none())
    }

    /// Whether the run and each of its subagents has a seat in the room.
    pub(super) fn seats_all(&self) -> bool {
        self.seat.is_some() && self.subagents.iter().all(|s| s.seat.is_some())
    }
}

/// A run seat of a subagent, and whether the main run's MCP server holds
/// its key: none when that is not known.
struct RunSeat {
    /// Its seat in the personal room; none when the record holds none.
    seat: Option<SeatId>,
    key_held: Option<bool>,
}

/// The run seats of each subagent the record holds of `harness_session`,
/// by run name, in the order they were kept. `main` is the writer of the
/// main run's run seat, which its MCP server holds the key of. Then how
/// many run seats that server's start marker names by no writer: with any,
/// it is not known whether the server holds the key of a run seat it does
/// not name.
fn subagents_run_seats(
    taking: &Taking,
    harness_session: &str,
    main: WriterId,
) -> Result<(BTreeMap<String, Vec<RunSeat>>, usize), AdminError> {
    let (store, node) = (&taking.store, taking.node.this());
    let mut runs: BTreeMap<String, Vec<RunSeat>> = BTreeMap::new();
    let rows = store.runs_of(harness_session)?;
    let (held, unread) = held_beside(&taking.home, main);
    for row in rows.iter().filter(|row| row.agent_id.is_some()) {
        let key_held = match held.contains(&row.writer) {
            false if unread > 0 => None,
            named => Some(named),
        };
        let seat = join::personal_room_seats(store, node, &[row.writer])?.pop_first();
        let run_seats = runs.entry(row.run_name()).or_default();
        run_seats.push(RunSeat { seat, key_held });
    }

    Ok((runs, unread))
}

/// A subagent of the run's harness session.
pub(super) struct Subagent {
    /// Its run's name.
    run: String,
    /// Its seat in the room.
    seat: Option<SeatId>,
    /// Whether the main run's MCP server holds its run-seat key: none when
    /// that is not known.
    key_held: Option<bool>,
}

impl Subagent {
    /// The subagent of the run `run` with `run_seats`, in the order they
    /// were kept, `in_room` naming the seat one of them joined the room
    /// with. Only the run seat whose key is held can still join, so its
    /// seat counts; with none held it is the newest joined.
    fn new(run: String, run_seats: &[RunSeat], in_room: &dyn Fn(SeatId) -> Option<SeatId>) -> Self {
        let held = run_seats.iter().rev().find(|s| s.key_held == Some(true));
        let joined = |s: &RunSeat| s.seat.and_then(in_room);
        let seat = match held {
            Some(held) => joined(held),
            None => run_seats.iter().rev().find_map(joined),
        };

        Self {
            run,
            seat,
            key_held: held
                .or(run_seats.last())
                .map_or(Some(false), |s| s.key_held),
        }
    }

    /// What a person reads of it.
    pub(super) fn text(&self) -> String {
        let run = inline(&self.run);
        match (self.seat, self.key_held) {
            (Some(seat), _) => format!("  subagent {run} has a seat there, run seat {seat}"),
            (None, Some(true)) => format!("  subagent {run} joins with it, but has not yet"),
            (None, None) => format!(
                "  subagent {run} has no seat there yet: whether the run's MCP server holds its \
                 run-seat key cannot be read, so it may join only once the harness continues it"
            ),
            (None, Some(false)) => format!(
                "  subagent {run} has no seat there: the run's MCP server does not hold its \
                 run-seat key, so it joins once the harness continues it"
            ),
        }
    }

    /// The JSON form of it.
    pub(super) fn json(&self) -> Value {
        json!({
            "run": self.run,
            "seat": self.seat.map(|seat| seat.to_string()),
            "run_seat_key_held": self.key_held,
        })
    }
}

/// The writers of every run seat whose key the running MCP server holds
/// that holds the one of `writer`, and how many its start marker names by
/// no writer: none once it stopped.
fn held_beside(home: &Home, writer: WriterId) -> (Vec<WriterId>, usize) {
    let mut servers = capture::held_run_seats(home).into_iter();
    let of_run = servers.find(|(held, _)| held.contains(&writer));

    of_run.unwrap_or_default()
}

#[cfg(test)]
mod tests;
