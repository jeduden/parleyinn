//! A run's join to a room its principal asked for (LANE-23).
//!
//! The ask is a principal act in this node's device seat in the room
//! (OWN-02). It names the run's run seat in the personal room, whose key
//! the run's MCP server holds. That server then records the run's join
//! request, the join and the joining seat's certificate record in one
//! transaction.
//!
//! No table maps a run to its seats: a seat outside the personal room is
//! a run's when its writer begins with a join naming that run's seat in
//! the personal room (I10). The join adds the seat only when it names
//! such an ask of this node's principal, for that run seat and that room
//! (I8).

use std::collections::{BTreeMap, BTreeSet};

use key::certificate::{SeatCertificate, SeatKind};
use key::random::{Entropy, draw};
use key::signing::SeatKey;
use record::event::{EventKind, Provenance};
use record::id::{Address, RoomId, SeatId, Seq, WriterId};
use serde_json::{Value, json};
use store::{Store, StoreError, StoredSeat};

use crate::node::{Node, ThisNode, certificate_record, certified_by, new_event, seat_record};
use crate::purge::kept::{self, KeptActs};
use crate::{AdminError, quarantine};

/// The act that asks for a run to join a room.
pub const ASK: &str = "join_ask";

/// The field naming the run seat, in the personal room, of the run an
/// ask or a join is for.
pub const PERSONAL_ROOM_SEAT: &str = "personal_room_seat";

/// What an ask covers besides the join itself, which it MUST say.
pub const COVERS: &str = "the branches the room names later by branch links";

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
    /// when it is another act, does not read or does not say what it
    /// covers, which it MUST (LANE-23).
    #[must_use]
    pub fn read(address: Address, content: &Value) -> Option<Self> {
        is_ask(content).then_some(())?;
        (content.get("covers")?.as_str()? == COVERS).then_some(())?;
        let (room, personal_room_seat) = room_and_seat(content)?;

        Some(Self {
            address,
            room,
            personal_room_seat,
        })
    }
}

/// Whether `content` is that of an ask, whether or not it reads as one.
#[must_use]
pub fn is_ask(content: &Value) -> bool {
    content.get("act").and_then(Value::as_str) == Some(ASK)
}

/// The room and the run seat in the personal room `content` names.
fn room_and_seat(content: &Value) -> Option<(RoomId, SeatId)> {
    let room = RoomId::parse(content.get("room")?.as_str()?).ok()?;
    let seat = SeatId::parse(content.get(PERSONAL_ROOM_SEAT)?.as_str()?).ok()?;

    Some((room, seat))
}

/// A seat a run joined a room with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JoinedSeat {
    pub seat: SeatId,
    pub writer: WriterId,
    pub room: RoomId,
    /// The run's run seat in the personal room.
    pub personal_room_seat: SeatId,
    /// Where the record holds the ask the run joined on.
    pub ask: Address,
}

impl JoinedSeat {
    /// The seat `seat` as the join of `content`, its writer's first
    /// event, names it; none when that join does not read or names
    /// another room.
    fn read(seat: &StoredSeat, content: &Value) -> Option<Self> {
        let (room, personal_room_seat) = room_and_seat(content)?;
        let (ask, _) = Address::parse(content.get(ASK)?.as_str()?).ok()?;

        (room == seat.room).then_some(Self {
            seat: seat.seat,
            writer: seat.writer,
            room,
            personal_room_seat,
            ask,
        })
    }

    /// Whether `ask` is the one the join names, for its run and room.
    fn is_on(&self, ask: &Ask) -> bool {
        (ask.address, ask.room, ask.personal_room_seat)
            == (self.ask, self.room, self.personal_room_seat)
    }
}

/// The joins `store` holds, by the seat each added.
type Joins = Vec<(StoredSeat, Result<Option<Value>, StoreError>)>;

/// The writer of each seat of `joins` whose join reads as one of a run
/// whose run seat in the personal room is among `seats`, with that run
/// seat's writer. The device key that certified the run seat certified the
/// joined seat too, so that no other node's seat counts as this run's
/// (I8). No seat a join added is such a run seat. A join on no ask counts
/// here, unlike in [`joined_seats`]: the run wrote that log all the same,
/// so what names the run covers it (I5).
///
/// # Errors
///
/// Fails when the certificate of such a run seat, or of a seat whose join
/// names one, does not read: no one can tell then whose the joined seat
/// is (I6).
fn of_runs(
    joins: &Joins,
    seats: &[StoredSeat],
) -> Result<BTreeMap<WriterId, WriterId>, AdminError> {
    let added: BTreeSet<WriterId> = joins.iter().map(|(s, _)| s.writer).collect();
    let run_seats: BTreeMap<SeatId, &StoredSeat> = seats
        .iter()
        .filter(|s| !added.contains(&s.writer))
        .map(|s| (s.seat, s))
        .collect();
    let mut found = BTreeMap::new();
    for (seat, content) in joins {
        let content = content.as_ref().ok().and_then(Option::as_ref);
        let joined = content.and_then(|c| JoinedSeat::read(seat, c));
        let Some(run_seat) = joined.and_then(|j| run_seats.get(&j.personal_room_seat)) else {
            continue;
        };
        let certifying = |s: &StoredSeat| SeatCertificate::from_value(&s.certificate);
        let (key, _) = (certifying(run_seat)?.certifying_key, certifying(seat)?);
        if certified_by(&key, seat, SeatKind::Run) {
            found.insert(seat.writer, run_seat.writer);
        }
    }

    Ok(found)
}

/// The writers of the seats among `seats` that a run already among them
/// joined a room with, and how many joins cannot be read back. Such a
/// join, and one that names no run seat of `seats`, gives no writer.
pub(crate) fn joined_by_runs_among(
    store: &Store,
    seats: &[StoredSeat],
) -> Result<(BTreeSet<WriterId>, usize), AdminError> {
    let joins = store.joined_seats(None)?;
    let unread = joins.iter().filter(|(_, join)| join.is_err()).count();

    Ok((of_runs(&joins, seats)?.into_keys().collect(), unread))
}

/// The run each writer records, by its name: that of each run seat ingest
/// recorded a run for, and of each seat such a run joined a room with.
///
/// # Errors
///
/// Fails when the store does, or when any join, or the certificate that
/// tells whose it is, cannot be read back, as it may be of a run whoever
/// asks names (I5).
pub(crate) fn run_names(store: &Store) -> Result<BTreeMap<WriterId, String>, AdminError> {
    let runs = store.ingested_runs()?.into_iter();
    let mut names: BTreeMap<WriterId, String> = runs.map(|r| (r.writer, r.run_name())).collect();
    let joins = store.joined_seats(None)?;
    if joins.is_empty() {
        return Ok(names);
    }
    let mut seats = Vec::new();
    for writer in names.keys() {
        seats.extend(store.seat(*writer)?);
    }
    let joined = of_runs(&joins, &seats)?;
    for (_, content) in joins {
        content?;
    }
    // Each `run_seat` is one of `seats`, so `names` holds its run's name.
    let of_joined: Vec<_> = joined
        .into_iter()
        .filter_map(|(writer, run_seat)| Some((writer, names.get(&run_seat)?.clone())))
        .collect();
    names.extend(of_joined);

    Ok(names)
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
/// So is one in the personal room that names another. OWN-02 puts an act
/// there when its principal has no member seat in the room it names, and
/// until PRV-10 ships a run can join no such room (LANE-23): `parinn run
/// join` refuses it, and an MCP server that finds such an ask refuses and
/// counts it (I6).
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
    let seats = store.device_seats()?;
    let taking: Vec<WriterId> = seats
        .iter()
        .filter(|s| s.room == room && takes_asks(node, s))
        .map(|s| s.writer)
        .collect();
    if taking.is_empty() {
        return Ok(false);
    }
    let devices = quarantine::device_writers(store, node.personal_room)?;
    let kept = KeptActs::read(store, &devices)?;
    for writer in taking {
        let asked = kept
            .acts(store, writer)?
            .iter()
            .filter_map(|(seq, content)| Ask::read(Address::new(writer, *seq), content))
            .any(|ask| (ask.room, ask.personal_room_seat) == (room, seat));
        if asked {
            return Ok(true);
        }
    }

    Ok(false)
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

/// Why no one can tell which run joined.
const MALFORMED: &str =
    "a join does not say which run joined its room or on which ask, or names another room";

/// A join the record holds that adds no seat to a run's though it may be
/// one of its own. Whoever looks for that run's seats counts it (I6).
#[derive(Debug)]
pub enum LeftOut {
    /// It cannot be read back, so no one can tell which run joined `room`.
    Unreadable { room: RoomId, why: StoreError },
    /// The join at `join`, of a seat in `room`, does not say which run
    /// joined or on which ask, or names another room.
    Malformed { room: RoomId, join: Address },
    /// It is known to add none.
    NoRunSeat(NoRunSeat),
}

/// A join known to add no seat to a run's, whatever else it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoRunSeat {
    /// The join at this address names no ask of this node's principal for
    /// its run and room (LANE-23, I8).
    Unasked(Address),
    /// The join at this address is of a seat this node's device key did
    /// not certify as a run seat (I8). It may not read either.
    Uncertified(Address),
}

impl std::fmt::Display for NoRunSeat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unasked(join) => write!(
                f,
                "the join at {join} names no ask of this node's principal for its run and room"
            ),
            Self::Uncertified(join) => write!(
                f,
                "the join at {join} is of a seat this node's device key did not certify"
            ),
        }
    }
}

impl LeftOut {
    /// The room the run may have had a seat in by this join, so that its
    /// pins are named (I3); none for a join that is known to add none.
    #[must_use]
    pub fn room(&self) -> Option<RoomId> {
        match self {
            Self::Unreadable { room, .. } | Self::Malformed { room, .. } => Some(*room),
            Self::NoRunSeat(_) => None,
        }
    }
}

impl std::fmt::Display for LeftOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable { why, .. } => write!(f, "a join cannot be read back: {why}"),
            Self::Malformed { join, .. } => write!(f, "{MALFORMED}: the one at {join}"),
            Self::NoRunSeat(join) => write!(f, "{join}"),
        }
    }
}

/// The seats the runs whose run seats in the personal room are `seats`
/// joined a room with, by writer id, and each join left out as one that
/// adds none ([`NoRunSeat`]). What is missing then is no seat of the
/// run's, so nothing is short here, but whoever looks counts it (I6).
///
/// # Errors
///
/// Fails when the store does, or when any join of a seat this node's
/// device key certified cannot be read back, as it may be one of these
/// runs' (I6).
pub fn joined_seats(
    store: &Store,
    node: ThisNode,
    seats: &BTreeSet<SeatId>,
) -> Result<(Vec<JoinedSeat>, Vec<NoRunSeat>), AdminError> {
    let (found, left_out) = readable_joined_seats(store, node, seats)?;
    let mut none = Vec::new();
    for join in left_out {
        match join {
            LeftOut::Unreadable { why, .. } => return Err(why.into()),
            LeftOut::Malformed { .. } => return Err(AdminError::Node(MALFORMED)),
            LeftOut::NoRunSeat(join) => none.push(join),
        }
    }

    Ok((found, none))
}

/// The seats of [`joined_seats`] whose joins can be read back, and each
/// join left out ([`LeftOut`]): one that may be these runs', and one that
/// names them, or does not say whom it names, but adds no seat. A caller
/// that goes on without them counts them (I6).
///
/// # Errors
///
/// Fails when the store does.
pub fn readable_joined_seats(
    store: &Store,
    node: ThisNode,
    seats: &BTreeSet<SeatId>,
) -> Result<(Vec<JoinedSeat>, Vec<LeftOut>), AdminError> {
    let (mut found, mut left_out) = (Vec::new(), Vec::new());
    if seats.is_empty() {
        return Ok((found, left_out));
    }
    for (seat, content) in store.joined_seats(Some(node.personal_room))? {
        let (room, join) = (seat.room, Address::new(seat.writer, Seq::FIRST));
        let joined = content.map(|c| c.and_then(|c| JoinedSeat::read(&seat, &c)));
        if matches!(&joined, Ok(Some(j)) if !seats.contains(&j.personal_room_seat)) {
            continue;
        }
        // Whatever such a join says, it adds none of these runs a seat.
        if !node.certified(&seat, SeatKind::Run) {
            left_out.push(LeftOut::NoRunSeat(NoRunSeat::Uncertified(join)));
            continue;
        }
        match joined {
            Ok(Some(joined)) => found.push(joined),
            Ok(None) => left_out.push(LeftOut::Malformed { room, join }),
            Err(why) => left_out.push(LeftOut::Unreadable { room, why }),
        }
    }
    let named: Vec<Address> = found.iter().map(|j| j.ask).collect();
    let asks = asks_at(store, node, &named)?;
    let on_an_ask = |j: &JoinedSeat| asks.get(&j.ask).is_some_and(|ask| j.is_on(ask));
    let (found, unasked): (Vec<_>, Vec<_>) = found.into_iter().partition(on_an_ask);
    let unasked = unasked.iter().map(|j| Address::new(j.writer, Seq::FIRST));
    left_out.extend(unasked.map(|join| LeftOut::NoRunSeat(NoRunSeat::Unasked(join))));

    Ok((found, left_out))
}

/// The seat the run whose run seat in the personal room is `seat` joined
/// `room` with, if it did, and the joins left out, as
/// [`readable_joined_seats`] gives them: they keep no principal from
/// asking for the join again.
///
/// # Errors
///
/// Fails when the store does.
pub fn joined_seat(
    store: &Store,
    node: ThisNode,
    room: RoomId,
    seat: SeatId,
) -> Result<(Option<JoinedSeat>, Vec<LeftOut>), AdminError> {
    let (found, left_out) = readable_joined_seats(store, node, &[seat].into())?;

    Ok((found.into_iter().find(|j| j.room == room), left_out))
}

/// The newest run seat in the personal room among a run's `writers`: the
/// one an ask names, as the run's MCP server holds its key while it runs
/// (SEC-10). An ingest seat is passed over, and so is a seat this node's
/// device key did not certify.
///
/// The newest is the one whose certificate record comes last in the log of
/// this node's device seat in the personal room, whatever order `writers`
/// is in: one writer's log has a strict order, the same on each node that
/// holds it (I10).
///
/// # Errors
///
/// Fails when the store does, or a certificate record does not read back.
pub fn newest_personal_room_seat(
    store: &Store,
    node: ThisNode,
    writers: &[WriterId],
) -> Result<Option<SeatId>, AdminError> {
    let in_personal_room = |s: &StoredSeat| s.room == node.personal_room;
    let mut devices = store.device_seats()?.into_iter();
    let device = devices.find(|s| in_personal_room(s) && node.certified(s, SeatKind::Device));
    let Some(device) = device else {
        return Ok(None);
    };
    let certified = store.certified_writers(device.writer)?;
    for writer in certified.iter().rev().filter(|w| writers.contains(w)) {
        let seat = store.seat(*writer)?;
        let run_seat = seat.filter(|s| in_personal_room(s) && node.certified(s, SeatKind::Run));
        if let Some(seat) = run_seat {
            return Ok(Some(seat.seat));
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
    let cert = SeatCertificate::issue(node.device(), key, ask.room, SeatKind::Run, false)?;
    let seat = seat_record(&cert);
    let (room, address) = (ask.room.to_string(), ask.address.to_string());
    let request = [new_event(
        draw(entropy)?,
        EventKind::JoinRequest,
        Provenance::Assistant,
        json!({"room": room, ASK: address}),
    )];
    let join = [new_event(
        draw(entropy)?,
        EventKind::Join,
        Provenance::Assistant,
        json!({"room": room, PERSONAL_ROOM_SEAT: ask.personal_room_seat.to_string(), ASK: address}),
    )];
    let certificate = [new_event(
        draw(entropy)?,
        EventKind::CertificateRecord,
        Provenance::Structural,
        certificate_record(&cert),
    )];
    let appends = [
        (run_writer, &request[..]),
        (seat.writer, &join[..]),
        (node.device_writer(), &certificate[..]),
    ];
    store.add_seat_and_append_each(&seat, &appends)?;

    Ok(JoinedSeat {
        seat: seat.seat,
        writer: seat.writer,
        room: ask.room,
        personal_room_seat: ask.personal_room_seat,
        ask: ask.address,
    })
}

#[cfg(test)]
mod tests;
