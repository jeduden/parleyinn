//! A run's join to a room its principal asked for (LANE-23).

/// The act that asks for a run to join a room.
pub const ASK: &str = "join_ask";

/// The field naming the run seat, in the personal room, of the run an
/// ask or a join is for.
pub const PERSONAL_ROOM_SEAT: &str = "personal_room_seat";

/// What an ask covers besides the join itself, which it MUST say.
pub const COVERS: &str = "the branches the room names later by branch links";
