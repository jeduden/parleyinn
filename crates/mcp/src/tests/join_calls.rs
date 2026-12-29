//! What a run's join to a room changes for its MCP tools (LANE-23,
//! RCL-05): the counts of the room, and `room_join_request`.

use super::joined::{Joining, RUN};
use super::recall_calls::bound;
use super::*;
use administration::join::NoRunSeat;
use record::id::{Address, Seq};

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

/// I6, I8: a join on no ask of this node's principal adds its run no seat.
/// Each recall by the run says so, one refused for that seat too; the
/// counts of a room say so of any run's, each join once.
#[test]
fn a_join_on_no_ask_is_noted_by_every_recall_of_its_run_and_by_a_rooms_counts() {
    let mut j = Joining::new();
    j.add_run("s2");
    let writer = j.joined().writer;
    j.sql(
        "UPDATE events SET content = json_set(content, '$.act', 'x') \
         WHERE kind = 'principal_act' AND content LIKE '%join_ask%'",
    );
    let left_out = |tool| {
        let join = Address::new(writer, Seq::FIRST);
        let joins = [NoRunSeat::Unasked(join)].into();
        Note::JoinsLeftOut { tool, joins }
    };
    let mut server = j.server(RUN);
    let own = json!({"address": format!("{}:1", j.run.writer)});
    let calls = [
        ("event_get", own),
        ("event_search", json!({"query": "x"})),
        ("landmark_list", json!({})),
        ("pin_list", json!({})),
        ("stat_list", json!({})),
    ];
    for (tool, arguments) in calls {
        bound(&mut server, tool, arguments);
        assert_eq!(server.take_notes(), [left_out(tool)]);
    }

    let room = json!({"scope": "room", "room": j.room().to_string()});
    let refused = bound(&mut server, "stat_list", room);
    assert_eq!(refused["isError"], true);
    let notes = server.take_notes();
    assert!(notes.contains(&left_out("stat_list")), "{notes:?}");

    let personal = json!({"scope": "room"});
    for (run, runs) in [(RUN, 2), ("s2", 2)] {
        let mut server = j.server(run);
        let counts = bound(&mut server, "stat_list", personal.clone());
        assert_eq!(envelope_of(&counts)["structural"]["runs"], runs);
        let notes = server.take_notes();
        let told: Vec<_> = notes
            .iter()
            .filter(|n| matches!(n, Note::JoinsLeftOut { .. }))
            .collect();
        assert_eq!(told, [&left_out("stat_list")], "{run}");
    }
}

/// I6, I8: a subagent's join under a main run's seat that joined on no ask
/// of this node's principal adds it no seat: its recall counts that join
/// and does not reach the room.
#[test]
fn a_subagents_join_under_a_seat_that_joined_on_no_ask_is_noted_and_reaches_no_room() {
    let mut j = Joining::new();
    let subagent = j.add_subagent(RUN, "a1");
    let main = j.joined();
    let under = j.join_under(&subagent, &main);
    let mut server = j.server(&format!("{RUN}/a1"));
    let room = json!({"scope": "room", "room": j.room().to_string()});
    let reached = bound(&mut server, "stat_list", room.clone());
    assert_eq!(reached["isError"], false);
    let notes = server.take_notes();
    let left_out = |n: &Note| matches!(n, Note::JoinsLeftOut { .. });
    assert!(!notes.iter().any(left_out), "its main run's ask stands");
    j.sql(
        "UPDATE events SET content = json_set(content, '$.act', 'x') \
         WHERE kind = 'principal_act' AND content LIKE '%join_ask%'",
    );

    let refused = bound(&mut server, "stat_list", room);

    assert_eq!(refused["isError"], true);
    let left_out = Note::JoinsLeftOut {
        tool: "stat_list",
        joins: [NoRunSeat::Unasked(Address::new(under.writer, Seq::FIRST))].into(),
    };
    let notes = server.take_notes();
    assert!(notes.contains(&left_out), "{notes:?}");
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
