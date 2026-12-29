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
        let runs = subagents_run_seats(taking, harness_session, named.run_seat.writer)?;
        let own = named.run_seat.seat;
        let of_subagents = runs.values().flatten().map(|run_seat| run_seat.seat);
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
        })
    }

    /// Whether no join the run's MCP server records under the ask is
    /// missing: the run's, and that of each subagent whose run-seat key
    /// it holds.
    pub(super) fn is_complete(&self) -> bool {
        self.seat.is_some()
            && self
                .subagents
                .iter()
                .all(|s| s.seat.is_some() || !s.key_held)
    }

    /// Whether the run and each of its subagents has a seat in the room.
    pub(super) fn seats_all(&self) -> bool {
        self.seat.is_some() && self.subagents.iter().all(|s| s.seat.is_some())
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
pub(super) struct Subagent {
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
    pub(super) fn text(&self) -> String {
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
    pub(super) fn json(&self) -> Value {
        json!({
            "run": self.run,
            "seat": self.seat.map(|seat| seat.to_string()),
            "run_seat_key_held": self.key_held,
        })
    }
}

/// The writers of every run seat whose key the running MCP server holds
/// that holds the one of `writer`: none once it stopped.
fn held_beside(home: &Home, writer: WriterId) -> Vec<WriterId> {
    let (servers, _) = capture::held_run_seats(home);
    let mut of_run = servers.into_iter().filter(|held| held.contains(&writer));

    of_run.next().unwrap_or_default()
}

#[cfg(test)]
mod tests;
