//! `room_join_request` (§9.2, LANE-23): the calling run's join request to
//! a room. Until the rest of LANE-23 ships, a main agent's run joins only
//! when its own principal asked for it at a terminal, and the MCP server,
//! which holds the run's run-seat key, records that join once it takes up
//! the ask, and with it the join request, a room act of the run's
//! personal-room seat that names the room (`administration::join::record`).
//! So the record holds the join request in the run's own log, and this tool
//! records no second one: it answers with the run's seat id in the room once
//! the join has taken effect, and refuses a join request without that ask. A
//! refusal is fixed text, and the core that serves the call audits every
//! note of it and counts it as `join_refused` (I6), whatever
//! [`Note::is_failure`] says of it.
//!
//! A subagent joins under its harness session's main run's join, with no
//! ask of its own and no join request in the record. So its call waits for
//! its join once its main run was asked for, and is refused without that
//! ask.
//!
//! An ask covers only the run seat the run's MCP server then held, so one
//! taken before this server started covers the run, and its subagents, no
//! more.

use std::thread;
use std::time::Duration;

use administration::{AdminError, join};
use record::id::{RoomId, SeatId, WriterId};
use serde_json::{Value, json};
use store::{IngestedRun, StoredSeat};

use crate::{Note, Server};

/// How many looks at the record a call takes for the join its principal
/// asked for, and the pause between two: the MCP server looks for asks ten
/// times a second.
const LOOKS: u32 = 21;
const PAUSE: Duration = Duration::from_millis(100);

const NO_ROOM: &str = "room_join_request: the room is not a room id";
const NO_RUN: &str = "room_join_request: this server serves no run yet, so none can join a room";
const NOT_ASKED: &str = "room_join_request: no ask by your principal lets this run join that room; only they can ask, at a terminal, with parinn run join";
const SUBAGENT_NOT_ASKED: &str = "room_join_request: this run is a subagent's, which joins under its main run's join, and no ask by your principal lets its harness session's main run join that room; only they can ask, at a terminal, with parinn run join";
const NOT_YET: &str = "room_join_request: your principal asked for that join, but it has not taken effect yet; call again";
const UNREADABLE: &str = "room_join_request: the record cannot be read: run parinn verify";

/// What a join request without its principal's ask is noted as.
const NOT_ASKED_FOR: Note = Note::JoinRefused("no ask by its principal covers it");

/// Why a join request is refused: the text the agent gets, and the note.
struct Refused(&'static str, Note);

impl From<AdminError> for Refused {
    fn from(e: AdminError) -> Self {
        Self(UNREADABLE, Note::JoinUnread(e.to_string()))
    }
}

impl Server {
    /// Answers the run `run`'s call with `arguments`: the room and the
    /// run's seat id there, or an error when the run has no seat there.
    pub(crate) fn room_join_request(&self, arguments: &Value, run: Option<&str>) -> (String, bool) {
        self.join_request(arguments, run, &|| thread::sleep(PAUSE))
    }

    /// [`room_join_request`](Self::room_join_request), running `pause`
    /// between two looks for the join.
    fn join_request(
        &self,
        arguments: &Value,
        run: Option<&str>,
        pause: &dyn Fn(),
    ) -> (String, bool) {
        let found = requested(arguments).and_then(|room| {
            let seat = self.seat_in(room, run, pause)?;
            Ok(json!({"room": room.to_string(), "seat": seat.to_string()}))
        });

        match found {
            Ok(said) => (said.to_string(), false),
            Err(Refused(text, note)) => {
                self.notes.borrow_mut().push(note);
                (text.to_owned(), true)
            }
        }
    }

    /// The run's seat in `room`: its run seat in the personal room, where
    /// every run has one from its first event, or the one it joined the
    /// room with once its principal asked for it, or a subagent's main run.
    ///
    /// The first is the newest run seat this node's device key certified for
    /// the run, by the order of its device seat's log (I10).
    fn seat_in(
        &self,
        room: RoomId,
        run: Option<&str>,
        pause: &dyn Fn(),
    ) -> Result<SeatId, Refused> {
        let run = run.ok_or(Refused(NO_RUN, Note::JoinRefused("no run served")))?;
        let rows = self.store.ingested_runs().map_err(AdminError::from)?;
        let main = main_run_of(&rows, run);
        let not_asked = match main == run {
            true => NOT_ASKED,
            false => SUBAGENT_NOT_ASKED,
        };
        let not_asked = || Refused(not_asked, NOT_ASKED_FOR);
        let own = self.newest_seat(&rows, run)?.ok_or_else(not_asked)?.seat;
        if room == self.node.personal_room {
            return Ok(own);
        }
        let (found, _) = join::joined_seat(&self.store, self.node, room, own)?;
        if let Some(found) = found {
            return Ok(found.seat);
        }
        let main = self.newest_seat(&rows, main)?.ok_or_else(not_asked)?.seat;
        if !join::is_asked(&self.store, self.node, room, main)? {
            return Err(not_asked());
        }

        self.wait_for_join(room, own, pause)
    }

    /// The newest run seat in the personal room of the run `name` that
    /// `rows` record.
    fn newest_seat(
        &self,
        rows: &[IngestedRun],
        name: &str,
    ) -> Result<Option<StoredSeat>, AdminError> {
        let of_run = rows.iter().filter(|row| row.run_name() == name);
        let writers: Vec<WriterId> = of_run.map(|row| row.writer).collect();

        join::newest_personal_room_seat(&self.store, self.node, &writers)
    }

    /// The seat the run whose run seat in the personal room is `own` joins
    /// `room` with, once the MCP server recorded its join: refused after
    /// [`LOOKS`] looks without it, the caller's own the first, with why when
    /// a join left out may be the run's.
    fn wait_for_join(
        &self,
        room: RoomId,
        own: SeatId,
        pause: &dyn Fn(),
    ) -> Result<SeatId, Refused> {
        let mut left_out = Vec::new();
        for _ in 1..LOOKS {
            pause();
            let found;
            (found, left_out) = join::joined_seat(&self.store, self.node, room, own)?;
            if let Some(found) = found {
                return Ok(found.seat);
            }
        }

        // One left out may be this run's join, so its cause is told.
        Err(left_out
            .first()
            .map_or(Refused(NOT_YET, Note::JoinNotYet), |join| {
                Refused(UNREADABLE, Note::JoinUnread(join.to_string()))
            }))
    }
}

/// The name of the run whose ask lets the run `run` that `rows` record
/// join a room: its harness session's main run, itself for that one.
fn main_run_of<'a>(rows: &'a [IngestedRun], run: &'a str) -> &'a str {
    let row = rows.iter().find(|row| row.run_name() == run);

    row.map_or(run, |row| &row.harness_session)
}

/// The room `arguments` name.
fn requested(arguments: &Value) -> Result<RoomId, Refused> {
    let room = arguments["room"].as_str().map(RoomId::parse);

    room.and_then(Result::ok)
        .ok_or(Refused(NO_ROOM, Note::JoinRefused("no room id")))
}

#[cfg(test)]
mod tests;
