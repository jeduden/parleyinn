//! What a run's join to a room changes for its MCP tools (LANE-23,
//! RCL-05): the counts of the room, and `room_join_request`.

use super::joined::{Joining, RUN};
use super::recall_calls::bound;
use super::*;

#[test]
fn the_counts_of_a_room_hold_the_run_that_joined_it() {
    let mut j = Joining::new();
    j.add_run("s2");
    let room = json!({"scope": "room", "room": j.room().to_string()});
    j.joined();
    let mut server = j.server(RUN);

    let result = bound(&mut server, "stat_list", room);
    let personal = bound(&mut server, "stat_list", json!({"scope": "room"}));

    assert_eq!(envelope_of(&result)["structural"]["runs"], 1);
    assert_eq!(envelope_of(&personal)["structural"]["runs"], 2);
}
