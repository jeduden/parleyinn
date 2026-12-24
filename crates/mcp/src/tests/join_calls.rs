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

#[test]
fn the_counts_of_a_room_hold_the_subagent_that_joined_it_under_its_main_run() {
    let mut j = Joining::new();
    let subagent = j.add_subagent(RUN, "a1");
    j.add_subagent(RUN, "b2");
    let main = j.joined();
    j.join_under(&subagent, &main);
    let mut server = j.server(RUN);

    let room = json!({"scope": "room", "room": j.room().to_string()});
    let result = bound(&mut server, "stat_list", room);

    assert_eq!(envelope_of(&result)["structural"]["runs"], 2);
}

#[test]
fn the_counts_of_a_room_leave_out_a_run_whose_writer_has_no_seat() {
    let mut j = Joining::new();
    let unseated = store::IngestedRun {
        writer: record::id::WriterId::derive(&[9; 32]),
        path: "/t/s3.jsonl".to_owned(),
        harness_session: "s3".to_owned(),
        agent_id: None,
    };
    j.store.add_run(&unseated).unwrap();
    let mut server = j.server(RUN);

    let personal = bound(&mut server, "stat_list", json!({"scope": "room"}));

    assert_eq!(envelope_of(&personal)["structural"]["runs"], 1);
}

#[test]
fn a_request_to_join_a_room_is_served_to_the_run_that_made_the_call() {
    let mut j = Joining::new();
    let mut server = j.server(RUN);
    let room = json!({"room": j.room().to_string()});

    let refused = bound(&mut server, "room_join_request", room.clone());
    assert_eq!(refused["isError"], true);
    let text = refused["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("room_join_request: no ask by"), "{text}");
    assert_eq!(
        server.take_notes(),
        [Note::JoinRefused("no ask by its principal covers it")]
    );

    let joined = j.joined();
    let answered = bound(&mut server, "room_join_request", room);

    assert_eq!(answered["isError"], false, "{answered}");
    let text = answered["content"][0]["text"].as_str().unwrap();
    let said: Value = serde_json::from_str(text).unwrap();
    assert_eq!(said["seat"], joined.seat.to_string());
    assert_eq!(server.take_notes(), []);
}
