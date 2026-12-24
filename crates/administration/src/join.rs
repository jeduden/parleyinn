//! A run's join to a room its principal asked for (LANE-23).
//!
//! The ask is a principal act in this node's device seat in the room
//! (OWN-02). It names the run's run seat in the personal room, whose key
//! the run's MCP server holds. That server then records the run's join
//! request, the join and the joining seat's certificate record in one
//! transaction. The ask covers every subagent of the run's harness
//! session too: the server records each one's join under that main run's,
//! with no join request.
//!
//! No table maps a run to its seats: a seat outside the personal room is
//! a run's when its writer begins with a join naming that run's seat in
//! the personal room (I10). The join adds the seat only when it names
//! such an ask of this node's principal, for that run seat and that room
//! (I8). A subagent's join names its main run's seat in the room in place
//! of the ask, and adds the seat only when that one joined on such an ask:
//! a seat that itself names a main run's seat lets no other join.

use std::collections::{BTreeMap, BTreeSet};

use key::certificate::{SeatCertificate, SeatKind};
use key::random::{Entropy, draw};
use key::signing::SeatKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, RoomId, SeatId, WriterId};
use serde_json::{Value, json};
use store::{NewEvent, Store, StoreError, StoredSeat};

use crate::node::{Node, ThisNode, certificate_record, new_event, seat_record};
use crate::purge::kept::{self, KeptActs};
use crate::{AdminError, quarantine};

/// The act that asks for a run to join a room.
pub const ASK: &str = "join_ask";

/// The field naming the run seat, in the personal room, of the run an
/// ask or a join is for.
pub const PERSONAL_ROOM_SEAT: &str = "personal_room_seat";

/// The field naming, in a subagent's join, its harness session's main
/// run's seat in the room, in place of an ask.
pub const MAIN_RUN_SEAT: &str = "main_run_seat";

/// What an ask covers besides the join itself, which it MUST say.
pub const COVERS: &str = "every subagent of the run's harness session, later ones included, \
                          and the branches the room names later by branch links";

/// A principal's ask for one of its runs to join a room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ask {
    /// Where the record holds it.
    pub address: Address,
    pub room: RoomId,
    /// The run's run seat in the personal room.
    pub personal_room_seat: SeatId,
}

impl Ask {
    /// The ask the principal act at `address` makes with `content`; none
    /// when it is another act or does not read.
    #[must_use]
    pub fn read(address: Address, content: &Value) -> Option<Self> {
        (content.get("act")?.as_str()? == ASK).then_some(())?;
        let (room, personal_room_seat) = room_and_seat(content)?;

        Some(Self {
            address,
            room,
            personal_room_seat,
        })
    }
}

/// The room and the run seat in the personal room `content` names.
fn room_and_seat(content: &Value) -> Option<(RoomId, SeatId)> {
    let room = RoomId::parse(content.get("room")?.as_str()?).ok()?;
    let seat = SeatId::parse(content.get(PERSONAL_ROOM_SEAT)?.as_str()?).ok()?;

    Some((room, seat))
}

/// What a run's join rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinedOn {
    /// Its principal's ask, by where the record holds it: a main run's.
    Ask(Address),
    /// Its harness session's main run's seat in the room: a subagent's.
    MainRunSeat(SeatId),
}

impl JoinedOn {
    /// What the join of `content` rests on; none when it names both or
    /// neither, or one that does not parse.
    fn read(content: &Value) -> Option<Self> {
        let named = |field| content.get(field).map(Value::as_str);

        match (named(ASK), named(MAIN_RUN_SEAT)) {
            (Some(ask), None) => Address::parse(ask?).ok().map(|(ask, _)| Self::Ask(ask)),
            (None, Some(seat)) => SeatId::parse(seat?).ok().map(Self::MainRunSeat),
            _ => None,
        }
    }
}

/// A seat a run joined a room with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JoinedSeat {
    pub seat: SeatId,
    pub writer: WriterId,
    pub room: RoomId,
    /// The run's run seat in the personal room.
    pub personal_room_seat: SeatId,
    pub on: JoinedOn,
}

impl JoinedSeat {
    /// The seat whose first key is `key` in `room`, for the run whose run
    /// seat in the personal room is `personal_room_seat`.
    fn new(key: &SeatKey, room: RoomId, personal_room_seat: SeatId, on: JoinedOn) -> Self {
        let key = key.public();

        Self {
            seat: SeatId::derive(&room, key.as_bytes()),
            writer: WriterId::derive(key.as_bytes()),
            room,
            personal_room_seat,
            on,
        }
    }

    /// The seat `seat` as the join of `content`, its writer's first
    /// event, names it; none when that join does not read or names
    /// another room.
    fn read(seat: &StoredSeat, content: &Value) -> Option<Self> {
        let (room, personal_room_seat) = room_and_seat(content)?;
        let on = JoinedOn::read(content)?;

        (room == seat.room).then_some(Self {
            seat: seat.seat,
            writer: seat.writer,
            room,
            personal_room_seat,
            on,
        })
    }

    /// The content of its join, which [`read`](Self::read) reads.
    fn content(&self) -> Value {
        let (field, on) = match self.on {
            JoinedOn::Ask(ask) => (ASK, ask.to_string()),
            JoinedOn::MainRunSeat(seat) => (MAIN_RUN_SEAT, seat.to_string()),
        };

        json!({
            "room": self.room.to_string(),
            PERSONAL_ROOM_SEAT: self.personal_room_seat.to_string(),
            field: on,
        })
    }

    /// Its harness session's main run's seat in the room: itself, or the
    /// one a subagent's join names.
    fn main_run_seat(&self) -> SeatId {
        match self.on {
            JoinedOn::Ask(_) => self.seat,
            JoinedOn::MainRunSeat(main) => main,
        }
    }

    /// Where the record holds the ask its join names; none for a
    /// subagent's.
    fn ask(&self) -> Option<Address> {
        match self.on {
            JoinedOn::Ask(address) => Some(address),
            JoinedOn::MainRunSeat(_) => None,
        }
    }

    /// Whether `ask` is the one the join names, for its run and room.
    fn is_on(&self, ask: &Ask) -> bool {
        (Some(ask.address), ask.room, ask.personal_room_seat)
            == (self.ask(), self.room, self.personal_room_seat)
    }
}

/// Whether `seat` is this node's device seat in a room a run can join.
/// Every run has a seat in the personal room from its first event, so no
/// ask names that one.
fn takes_asks(node: ThisNode, seat: &StoredSeat) -> bool {
    seat.room != node.personal_room && node.certified(seat, SeatKind::Device)
}

/// The ask the record holds at `address`, a purged one included: none
/// when no ask is there, or when its writer is not the one of this node's
/// device seat in the room it names, so it is no principal act of this
/// node's principal. An ask to join the personal room is none either.
///
/// # Errors
///
/// Fails when the store does.
pub fn ask_at(store: &Store, node: ThisNode, address: Address) -> Result<Option<Ask>, AdminError> {
    Ok(asks_at(store, node, &[address])?.remove(&address))
}

/// The ask at each of `addresses` that holds one, as [`ask_at`] reads it.
///
/// # Errors
///
/// Fails when the store does.
pub fn asks_at(
    store: &Store,
    node: ThisNode,
    addresses: &[Address],
) -> Result<BTreeMap<Address, Ask>, AdminError> {
    let mut found = BTreeMap::new();
    for (address, content) in kept::principal_acts_at(store, node.personal_room, addresses)? {
        let seat = store.seat(address.writer)?;
        let ask = seat
            .zip(Ask::read(address, &content))
            .filter(|(seat, ask)| ask.room == seat.room && takes_asks(node, seat));
        found.extend(ask.map(|(_, ask)| (address, ask)));
    }

    Ok(found)
}

/// Whether this node's principal asked for the run whose run seat in the
/// personal room is `seat` to join `room`. An ask a purge erased still
/// asks: its tombstone keeps what it names (ADM-07).
///
/// # Errors
///
/// Fails when the store does.
pub fn is_asked(
    store: &Store,
    node: ThisNode,
    room: RoomId,
    seat: SeatId,
) -> Result<bool, AdminError> {
    let seats = store.seats()?;
    let device = seats
        .iter()
        .find(|s| s.room == room && takes_asks(node, s))
        .map(|s| s.writer);
    let Some(writer) = device else {
        return Ok(false);
    };
    let devices = quarantine::device_writers(store, node.personal_room)?;
    let acts = KeptActs::read(store, &devices)?.acts(store, writer)?;

    Ok(acts
        .iter()
        .filter_map(|(seq, content)| Ask::read(Address::new(writer, *seq), content))
        .any(|ask| (ask.room, ask.personal_room_seat) == (room, seat)))
}

/// The seats in this node's personal room of the writers `writers`: a run's
/// own there, one for each MCP server that recorded it (REC-02), and the
/// seat ingest starts (REC-19).
///
/// # Errors
///
/// Fails when the store does.
pub fn personal_room_seats(
    store: &Store,
    node: ThisNode,
    writers: &[WriterId],
) -> Result<BTreeSet<SeatId>, AdminError> {
    let mut found = BTreeSet::new();
    for writer in writers {
        let seat = store.seat(*writer)?;
        found.extend(
            seat.filter(|s| s.room == node.personal_room)
                .map(|s| s.seat),
        );
    }

    Ok(found)
}

/// The seats the runs whose run seats in the personal room are `seats`
/// joined a room with, by writer id. A join adds one only when this
/// node's device key certified its seat as a run seat, and when it names
/// an ask of this node's principal for that run and room or, a subagent's,
/// a main run's seat that joined that room on such an ask.
///
/// # Errors
///
/// Fails when the store does, or when any join cannot be read back, as
/// it may be one of these runs' (I6).
pub fn joined_seats(
    store: &Store,
    node: ThisNode,
    seats: &BTreeSet<SeatId>,
) -> Result<Vec<JoinedSeat>, AdminError> {
    let (found, unread) = readable_joined_seats(store, node, seats)?;

    unread
        .into_iter()
        .next()
        .map_or(Ok(found), |why| Err(why.into()))
}

/// The seats of [`joined_seats`] whose joins can be read back, and why
/// each other join of the record cannot be. No one can tell whose run
/// joined with it, so a caller that goes on without it counts it (I6).
///
/// A subagent's join adds a seat under any main run's seat in that room
/// that joined on an ask: the record is not asked whether that run is its
/// own harness session's main run. The MCP server that records the join
/// picks that one, through `RunSeats::join_under` of live ingest.
///
/// # Errors
///
/// Fails when the store does.
pub fn readable_joined_seats(
    store: &Store,
    node: ThisNode,
    seats: &BTreeSet<SeatId>,
) -> Result<(Vec<JoinedSeat>, Vec<StoreError>), AdminError> {
    let (mut joins, mut unread) = (Vec::new(), Vec::new());
    if seats.is_empty() {
        return Ok((Vec::new(), unread));
    }
    for (seat, content) in store.joined_seats(Some(node.personal_room))? {
        match content {
            Ok(content) => {
                let joined = content.and_then(|c| JoinedSeat::read(&seat, &c));
                joins.extend(joined.map(|joined| (seat, joined)));
            }
            Err(why) => unread.push(why),
        }
    }

    Ok((added(store, node, &joins, seats)?, unread))
}

/// A join that reads: its seat as the store holds it, and as the join
/// names it.
type Join = (StoredSeat, JoinedSeat);

/// The seats `joins` add for the runs whose run seats in the personal room
/// are `seats`. A hook waits for this, so of the record's other joins only
/// those of the main runs' seats these name are checked, and the asks are
/// looked up at once (NFR-01).
///
/// # Errors
///
/// Fails when the store does.
fn added(
    store: &Store,
    node: ThisNode,
    joins: &[Join],
    seats: &BTreeSet<SeatId>,
) -> Result<Vec<JoinedSeat>, AdminError> {
    let of_runs = |joined: &JoinedSeat| seats.contains(&joined.personal_room_seat);
    let runs = joins.iter().filter(|(_, joined)| of_runs(joined));
    let mains: BTreeSet<SeatId> = runs.map(|(_, joined)| joined.main_run_seat()).collect();
    let of_mains = joins.iter().filter(|(_, j)| mains.contains(&j.seat));
    let asked = asked_seats(store, node, &of_mains.collect::<Vec<_>>())?;
    let adds = |seat: &StoredSeat, joined: &JoinedSeat| match joined.on {
        JoinedOn::Ask(_) => asked.contains(&(joined.room, joined.seat)),
        JoinedOn::MainRunSeat(main) => {
            asked.contains(&(joined.room, main)) && node.certified(seat, SeatKind::Run)
        }
    };
    let found = joins.iter().filter(|(seat, j)| of_runs(j) && adds(seat, j));

    Ok(found.map(|(_, joined)| *joined).collect())
}

/// The room and seat of each of `joins` that names an ask of this node's
/// principal for its run and room, and whose seat this node's device key
/// certified as a run seat.
///
/// # Errors
///
/// Fails when the store does.
fn asked_seats(
    store: &Store,
    node: ThisNode,
    joins: &[&Join],
) -> Result<BTreeSet<(RoomId, SeatId)>, AdminError> {
    let named: Vec<Address> = joins.iter().filter_map(|(_, j)| j.ask()).collect();
    let asks = asks_at(store, node, &named)?;
    let asked = joins.iter().filter(|(seat, joined)| {
        let ask = joined.ask().and_then(|address| asks.get(&address));
        ask.is_some_and(|ask| joined.is_on(ask)) && node.certified(seat, SeatKind::Run)
    });

    Ok(asked.map(|(_, j)| (j.room, j.seat)).collect())
}

/// The seat the run whose run seat in the personal room is `seat` joined
/// `room` with, if it did. A join that cannot be read back is passed
/// over, so its principal can ask for it again.
///
/// # Errors
///
/// Fails when the store does.
pub fn joined_seat(
    store: &Store,
    node: ThisNode,
    room: RoomId,
    seat: SeatId,
) -> Result<Option<JoinedSeat>, AdminError> {
    let (found, _) = readable_joined_seats(store, node, &[seat].into())?;

    Ok(found.into_iter().find(|j| j.room == room))
}

/// The newest run seat in the personal room of a run's `writers`, given
/// in the order they were kept: the one an ask names, as the run's MCP
/// server holds its key while it runs (SEC-10). An ingest seat is passed
/// over.
///
/// # Errors
///
/// Fails when the store does.
pub fn newest_personal_room_seat(
    store: &Store,
    node: ThisNode,
    writers: &[WriterId],
) -> Result<Option<StoredSeat>, AdminError> {
    for writer in writers.iter().rev() {
        let seat = store.seat(*writer)?;
        let run_seat =
            seat.filter(|s| s.room == node.personal_room && node.certified(s, SeatKind::Run));
        if run_seat.is_some() {
            return Ok(run_seat);
        }
    }

    Ok(None)
}

/// Records the join `ask` asks for, with the seat key `key`, which its
/// caller keeps in memory alone (SEC-10): in one transaction the join
/// request, in `run_writer`, the writer of the run's run seat in the
/// personal room; the join, the first event of the joining seat's writer;
/// and that seat's certificate record, in this node's device seat.
///
/// # Errors
///
/// Fails, recording nothing, when the random source or the store does.
pub fn record(
    store: &mut Store,
    node: &Node,
    key: &SeatKey,
    run_writer: WriterId,
    ask: &Ask,
    entropy: &mut dyn Entropy,
) -> Result<JoinedSeat, AdminError> {
    let on = JoinedOn::Ask(ask.address);
    let joined = JoinedSeat::new(key, ask.room, ask.personal_room_seat, on);
    let request = [new_event(
        draw(entropy)?,
        EventKind::JoinRequest,
        Provenance::Assistant,
        json!({"room": ask.room.to_string(), ASK: ask.address.to_string()}),
    )];
    let before = [(run_writer, &request[..])];

    record_join(store, node, key, joined, &before, entropy)
}

/// Records the join of the subagent whose run seat in the personal room is
/// `personal_room_seat` under `main`, its harness session's main run's
/// seat in that room, with the seat key `key`, which its caller keeps in
/// memory alone (SEC-10): in one transaction the join, the first event of
/// the joining seat's writer, and that seat's certificate record, in this
/// node's device seat. A subagent makes no join request (LANE-23).
///
/// # Errors
///
/// Fails, recording nothing, when the random source or the store does.
pub fn record_under(
    store: &mut Store,
    node: &Node,
    key: &SeatKey,
    main: &JoinedSeat,
    personal_room_seat: SeatId,
    entropy: &mut dyn Entropy,
) -> Result<JoinedSeat, AdminError> {
    let on = JoinedOn::MainRunSeat(main.seat);
    let joined = JoinedSeat::new(key, main.room, personal_room_seat, on);

    record_join(store, node, key, joined, &[], entropy)
}

/// Records, in one transaction, the seat `joined`, whose first key is
/// `key`: `before`, then its join, the first event of its writer, and its
/// certificate record, in this node's device seat.
fn record_join(
    store: &mut Store,
    node: &Node,
    key: &SeatKey,
    joined: JoinedSeat,
    before: &[(WriterId, &[NewEvent])],
    entropy: &mut dyn Entropy,
) -> Result<JoinedSeat, AdminError> {
    let cert = SeatCertificate::issue(node.device(), key, joined.room, SeatKind::Run, false)?;
    let join = [new_event(
        draw(entropy)?,
        EventKind::Join,
        Provenance::Assistant,
        joined.content(),
    )];
    let certificate = [new_event(
        draw(entropy)?,
        EventKind::CertificateRecord,
        Provenance::Structural,
        certificate_record(&cert),
    )];
    let own = [
        (joined.writer, &join[..]),
        (node.device_writer(), &certificate[..]),
    ];
    store.add_seat_and_append_each(&seat_record(&cert), &[before, &own[..]].concat())?;

    Ok(joined)
}

#[cfg(test)]
mod tests;
