//! The recall scope of a call (RCL-05, I8). A call is served in the
//! scope `run` unless it names a wider one: the calling run, through
//! every writer of its seats whatever room each lies in; `room`, one of
//! its principal's rooms the run has a seat in; or `rooms`, every such
//! room. Only an explicit `scope` widens it, and each widened call is
//! noted for the caller to log. No agent's call reaches a foreign room
//! by any of them (RCL-10 names it).
//!
//! A run is found through the tool-use id of its call (PRV-14); a
//! server that holds no session binding serves no run, so it takes only
//! `room`, and only for the personal room: with no run there is no seat
//! to say which other rooms the caller has. The principal reading at a
//! terminal is no agent, and picks the scope of its own search
//! (VIEW-09): there `room` is any room this node holds that the call
//! names, by the argument or by an address, which in every form names
//! its event alone (RCL-08).

use std::cell::RefCell;
use std::collections::BTreeSet;

use administration::AdminError;
use administration::join::{self, NoRunSeat};
use administration::node::ThisNode;
use record::id::{RoomId, WriterId};
use serde_json::Value;
use store::{RecallReach, Store};

/// The refusals, each fixed text (RCL-04).
pub const BAD_SCOPE: &str = "the scope is none of run, room or rooms";
pub const BAD_ROOM: &str = "the room is not a room id";
pub const ROOM_CONFLICT: &str = "the address and the room argument name different rooms";
const NO_SEAT_IN_ROOM: &str = "the run has no seat in that room";
const ROOM_NEEDS_A_RUN: &str =
    "this server serves no run yet, so scope \"room\" serves only the personal room";
const ROOMS_NEED_A_RUN: &str = "scope \"rooms\" needs a run, and this server serves none yet";
const ROOM_NOT_HELD: &str = "this node holds no such room";

/// How far a call reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecallScope {
    Run,
    Room,
    Rooms,
}

impl RecallScope {
    /// The name a call spells it by.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Room => "room",
            Self::Rooms => "rooms",
        }
    }

    /// The scope `arguments` name: `run` when none.
    fn of(arguments: &Value) -> Result<Self, &'static str> {
        match &arguments["scope"] {
            Value::Null => Ok(Self::Run),
            Value::String(name) => match name.as_str() {
                "run" => Ok(Self::Run),
                "room" => Ok(Self::Room),
                "rooms" => Ok(Self::Rooms),
                _ => Err(BAD_SCOPE),
            },
            _ => Err(BAD_SCOPE),
        }
    }
}

/// What a call may reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub name: RecallScope,
    /// The calling run's writers, none while the server serves no run.
    current: BTreeSet<WriterId>,
    /// The rooms reached, for `room` and `rooms`.
    rooms: BTreeSet<RoomId>,
}

/// Where a call is served from.
pub struct Call<'a> {
    pub store: &'a Store,
    pub node: ThisNode,
    /// The calling run's name, once the server serves runs.
    pub run: Option<&'a str>,
    /// Whether a call with no run may read any room this node holds, as
    /// the principal's at a terminal may (VIEW-09).
    pub any_held_room: bool,
    /// Where the joins that add the run no seat are kept, for the caller
    /// to count (I6).
    pub joins_left_out: &'a RefCell<BTreeSet<NoRunSeat>>,
}

impl Call<'_> {
    /// The writers of the run `name`'s seats: those in the personal room,
    /// and those it joined a room with (LANE-23).
    fn run_writers(&self, name: &str) -> Result<BTreeSet<WriterId>, AdminError> {
        let mut writers = personal_room_writers(self.store, name)?;
        let own = join::personal_room_seats(self.store, self.node, &writers)?;
        let (joined, left_out) = join::joined_seats(self.store, self.node, &own)?;
        self.joins_left_out.borrow_mut().extend(left_out);
        writers.extend(joined.iter().map(|j| j.writer));

        Ok(writers.into_iter().collect())
    }

    /// The rooms the run has a seat in: its personal room from its first
    /// event, and the room of each seat of its writers (RCL-05).
    fn run_rooms(
        &self,
        writers: &BTreeSet<WriterId>,
    ) -> Result<BTreeSet<RoomId>, store::StoreError> {
        let mut rooms = BTreeSet::from([self.node.personal_room]);
        for writer in writers {
            rooms.extend(self.store.seat(*writer)?.map(|s| s.room));
        }

        Ok(rooms)
    }

    /// The rooms the calling run has a seat in, whichever `scope`, which
    /// its call was resolved to, reaches.
    pub(crate) fn rooms_of(&self, scope: &Scope) -> Result<BTreeSet<RoomId>, store::StoreError> {
        self.run_rooms(&scope.current)
    }

    /// Whether this node holds `room`: a seat it holds lies in it.
    fn holds(&self, room: RoomId) -> Result<bool, store::StoreError> {
        Ok(self.store.seats()?.iter().any(|seat| seat.room == room))
    }
}

/// The writers of the run `name`'s seats in the personal room, in the
/// order ingest kept them: a run seat for each MCP server that recorded
/// the run (REC-02), and the seat ingest starts (REC-19).
fn personal_room_writers(store: &Store, name: &str) -> Result<Vec<WriterId>, store::StoreError> {
    let runs = store.ingested_runs()?.into_iter();

    Ok(runs
        .filter(|r| r.run_name() == name)
        .map(|r| r.writer)
        .collect())
}

/// Why a scope cannot be served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Fixed text for the agent.
    Text(&'static str),
    /// The record cannot be read: why, for the log alone.
    Unreadable(String),
}

impl From<&'static str> for Refused {
    fn from(text: &'static str) -> Self {
        Self::Text(text)
    }
}

impl From<store::StoreError> for Refused {
    fn from(e: store::StoreError) -> Self {
        Self::Unreadable(e.to_string())
    }
}

impl From<AdminError> for Refused {
    fn from(e: AdminError) -> Self {
        Self::Unreadable(e.to_string())
    }
}

/// The scope `arguments` ask for. `named` is the room an address names,
/// which the `room` argument must not contradict. `no_run` is what a
/// call for the scope `run` is told when the server serves no run.
///
/// # Errors
///
/// Fails with fixed text naming what is wrong, or when the record
/// cannot be read.
pub fn resolve(
    call: &Call<'_>,
    arguments: &Value,
    named: Option<RoomId>,
    no_run: &'static str,
) -> Result<Scope, Refused> {
    let name = RecallScope::of(arguments)?;
    let argued = match &arguments["room"] {
        Value::Null => None,
        Value::String(text) => Some(RoomId::parse(text).map_err(|_| BAD_ROOM)?),
        _ => return Err(BAD_ROOM.into()),
    };
    if argued.zip(named).is_some_and(|(a, n)| a != n) {
        return Err(ROOM_CONFLICT.into());
    }
    let personal_room = call.node.personal_room;
    let room = argued.or(named).unwrap_or(personal_room);
    let current = match call.run {
        Some(run) => call.run_writers(run)?,
        None => BTreeSet::new(),
    };
    let rooms = match (name, call.run) {
        (RecallScope::Run, None) => return Err(no_run.into()),
        (RecallScope::Run, Some(_)) => BTreeSet::new(),
        (RecallScope::Room, None) if room == personal_room => BTreeSet::from([room]),
        (RecallScope::Room, None) if call.any_held_room => call
            .holds(room)?
            .then_some(BTreeSet::from([room]))
            .ok_or(ROOM_NOT_HELD)?,
        (RecallScope::Room, None) => return Err(ROOM_NEEDS_A_RUN.into()),
        (RecallScope::Room, Some(_)) => {
            let mine = call.run_rooms(&current)?;
            mine.contains(&room)
                .then_some(BTreeSet::from([room]))
                .ok_or(NO_SEAT_IN_ROOM)?
        }
        (RecallScope::Rooms, None) => return Err(ROOMS_NEED_A_RUN.into()),
        (RecallScope::Rooms, Some(_)) => call.run_rooms(&current)?,
    };

    Ok(Scope {
        name,
        current,
        rooms,
    })
}

impl Scope {
    /// Whether the scope reaches beyond the calling run, which each
    /// call is logged for.
    #[must_use]
    pub fn extends(&self) -> bool {
        self.name != RecallScope::Run
    }

    /// Whether the scope reaches an event of `writer`, whose seat lies
    /// in `room`.
    #[must_use]
    pub fn covers(&self, writer: WriterId, room: RoomId) -> bool {
        match self.name {
            RecallScope::Run => self.current.contains(&writer),
            RecallScope::Room | RecallScope::Rooms => self.rooms.contains(&room),
        }
    }

    /// Whether `writer` is one of the calling run's.
    #[must_use]
    pub fn is_current(&self, writer: WriterId) -> bool {
        self.current.contains(&writer)
    }

    /// The events a count over the scope reaches.
    #[must_use]
    pub fn reach(&self) -> RecallReach {
        match self.name {
            RecallScope::Run => RecallReach::Writers(self.current.iter().copied().collect()),
            RecallScope::Room | RecallScope::Rooms => {
                RecallReach::Rooms(self.rooms.iter().copied().collect())
            }
        }
    }

    /// The rooms and writers a search is limited to, narrowed to the
    /// writer a call's `run` argument names; none when nothing can
    /// match. A search with no writers and no rooms would reach every
    /// event, so a scope that reaches none returns none here.
    #[must_use]
    pub fn limits(&self, only: Option<WriterId>) -> Option<(Vec<RoomId>, Vec<WriterId>)> {
        let writers: Vec<WriterId> = match (self.name, only) {
            (RecallScope::Run, None) => self.current.iter().copied().collect(),
            (RecallScope::Run, Some(w)) => {
                self.current.contains(&w).then_some(w).into_iter().collect()
            }
            (_, only) => only.into_iter().collect(),
        };
        let rooms: Vec<RoomId> = self.rooms.iter().copied().collect();
        let nothing = match self.name {
            RecallScope::Run => writers.is_empty(),
            RecallScope::Room | RecallScope::Rooms => rooms.is_empty(),
        };

        (!nothing).then_some((rooms, writers))
    }
}

#[cfg(test)]
mod tests;
