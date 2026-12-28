//! `room_join_request` (§9.2, LANE-23): the calling run's join request to
//! a room. A run joins only when its own principal asked for it at a
//! terminal, and the MCP server, which holds the run's run-seat key,
//! records that join once it takes up the ask, and with it the join
//! request, a room act of the run's personal-room seat that names the room
//! (`administration::join::record`). So this tool need record no second
//! one: it answers with the run's seat id in the room once the join has
//! taken effect, and refuses a join request without that ask. A refusal is
//! fixed text, and its note is audited to the principal and counted as
//! `join_refused` by the core that serves the call (I6).
//!
//! An ask covers only the run seat the run's MCP server then held, so one
//! taken before this server started covers the run no more.

use std::thread;
use std::time::Duration;

use administration::{AdminError, join};
use record::id::{RoomId, SeatId};
use serde_json::{Value, json};

use crate::{Note, Server, scope};

/// How many looks at the record a call takes for the join its principal
/// asked for, and the pause between two: the MCP server looks for asks ten
/// times a second.
const LOOKS: u32 = 21;
const PAUSE: Duration = Duration::from_millis(100);

const NO_ROOM: &str = "room_join_request: the room is not a room id";
const NO_RUN: &str = "room_join_request: this server serves no run yet, so none can join a room";
const NOT_ASKED: &str = "room_join_request: no ask by your principal lets this run join that room; only they can ask, at a terminal, with parinn run join";
const NOT_YET: &str = "room_join_request: your principal asked for this run to join that room, but the join has not taken effect yet; call again";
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
    /// room with once its principal asked for it.
    ///
    /// The first is the newest that this node's device key certified, an
    /// ingest seat passed over, by the order in which its own MCP servers minted them. Another node that holds
    /// the same logs certified none of them, so it refuses the call: that
    /// order is about this node's own MCP servers, and decides no derived
    /// artifact (I10).
    fn seat_in(
        &self,
        room: RoomId,
        run: Option<&str>,
        pause: &dyn Fn(),
    ) -> Result<SeatId, Refused> {
        let run = run.ok_or(Refused(NO_RUN, Note::JoinRefused("no run served")))?;
        let writers = scope::personal_room_writers(&self.store, run).map_err(AdminError::from)?;
        let own = join::newest_personal_room_seat(&self.store, self.node, &writers)?
            .ok_or(Refused(NOT_ASKED, NOT_ASKED_FOR))?;
        if room == self.node.personal_room {
            return Ok(own);
        }
        let joined = || join::joined_seat(&self.store, self.node, room, own);
        let (found, mut left_out) = joined()?;
        if let Some(found) = found {
            return Ok(found.seat);
        }
        if !join::is_asked(&self.store, self.node, room, own)? {
            return Err(Refused(NOT_ASKED, NOT_ASKED_FOR));
        }
        for _ in 1..LOOKS {
            pause();
            let found;
            (found, left_out) = joined()?;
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

/// The room `arguments` name.
fn requested(arguments: &Value) -> Result<RoomId, Refused> {
    let room = arguments["room"].as_str().map(RoomId::parse);

    room.and_then(Result::ok)
        .ok_or(Refused(NO_ROOM, Note::JoinRefused("no room id")))
}

#[cfg(test)]
mod tests;
