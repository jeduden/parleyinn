use ingest::live::RunSeats;
use record::id::RoomId;

use super::super::tests::*;
use super::*;
use crate::EXIT_OK;

/// The line of a subagent the server holds no run-seat key of, and that
/// has no seat in the room.
fn not_held(agent: &str) -> String {
    format!(
        "  subagent {SESSION}/{agent} has no seat there: the run's MCP server does not hold its \
         run-seat key, so it joins once the harness continues it"
    )
}

/// The line of a subagent that has no seat in the room, and whose run-seat
/// key the server may hold.
fn not_known(agent: &str) -> String {
    format!(
        "  subagent {SESSION}/{agent} has no seat there yet: whether the run's MCP server holds \
         its run-seat key cannot be read, so it may join only once the harness continues it"
    )
}

/// An entry of the listing as JSON.
fn entry(agent: &str, seat: Option<SeatId>, held: impl Into<Option<bool>>) -> Value {
    json!({
        "run": format!("{SESSION}/{agent}"),
        "seat": seat.map(|s| s.to_string()),
        "run_seat_key_held": held.into(),
    })
}

#[test]
fn a_listing_warns_once_of_a_subagents_join_that_cannot_be_read_back() {
    let s = served_run(None);
    s.serve_subagent("a1");
    s.join(&[SESSION, &s.room], true);
    s.damage_join(Some("a1"));

    let (code, out, err) = s.join(&[SESSION, &s.room, "--json"], true);

    assert_eq!((code, err.as_str()), (EXIT_OK, UNREAD_WARNING));
    let listed = as_json(&out);
    assert_eq!(listed["act"], Value::Null, "the run had a seat");
    assert_eq!(listed["subagents"], json!([entry("a1", None, true)]));
    assert_eq!(joins_refused(&s.p), [left_out(1)]);
}

/// What the command printed with `--json`.
fn as_json(out: &str) -> Value {
    serde_json::from_str(out).unwrap()
}

#[test]
fn an_ask_lists_each_subagent_with_its_seat_or_why_it_has_none() {
    let s = served_run(None);
    s.serve_subagent("c3");
    s.restart();
    s.serve_subagent("b2");
    s.serve_subagent("a1");

    let (code, out, err) = s.join_pausing(&[SESSION, &s.room], &|| s.take_up_but(Some("b2")));

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let (seat, a1) = (s.joined().0[0].seat, s.subagents_seat("a1"));
    let (room, c3) = (&s.room, not_held("c3"));
    assert_eq!(
        out,
        format!(
            "run {SESSION} joined room {room} as run seat {seat}, with the contributor role\n  \
             subagent {SESSION}/a1 has a seat there, run seat {a1}\n  \
             subagent {SESSION}/b2 joins with it, but has not yet\n\
             {c3}\n\
             {COVERED}\n"
        )
    );
    assert_eq!(joins_refused(&s.p), [WAITED], "audited once");
}

#[test]
fn an_ask_as_json_lists_each_subagent_and_whether_its_key_is_held() {
    let s = served_run(None);
    s.serve_subagent("c3");
    s.restart();
    s.serve_subagent("b2");
    s.serve_subagent("a1");
    let args = [SESSION, &s.room, "--json"];

    let (code, out, _) = s.join_pausing(&args, &|| s.take_up_but(Some("b2")));

    assert_eq!(code, EXIT_OK);
    let v = as_json(&out);
    let a1 = s.subagents_seat("a1");
    let want = [
        entry("a1", Some(a1), true),
        entry("b2", None, true),
        entry("c3", None, false),
    ];
    assert_eq!(v["subagents"], json!(want));
    assert_eq!(v["seat"], json!(s.joined().0[0].seat.to_string()));
}

#[test]
fn an_ask_not_taken_up_yet_lists_the_subagents_that_join_with_the_run() {
    let s = served_run(None);
    s.serve_subagent("a1");

    let (_, out, _) = s.join(&[SESSION, &s.room], false);

    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 3, "{out}");
    assert!(lines[0].starts_with("your ask is recorded, but run "));
    let waits = format!("  subagent {SESSION}/a1 joins with it, but has not yet");
    assert_eq!(lines[1..], [waits.as_str(), COVERED]);
}

#[test]
fn an_ask_waits_for_no_subagent_whose_key_the_server_does_not_hold() {
    let s = served_run(None);
    s.serve_subagent("c3");
    s.restart();

    let (code, _, _) = s.join(&[SESSION, &s.room], true);

    assert_eq!(code, EXIT_OK);
    assert!(joins_refused(&s.p).is_empty(), "nothing timed out");
}

/// I6: a start marker line that names no writer may be the subagent's.
#[test]
fn an_ask_waits_for_a_subagent_whose_key_the_server_may_hold_and_counts_the_lines() {
    let s = served_run(None);
    s.serve_subagent("b2");
    s.serve_subagent("a1");
    s.damage_marker_line("a1");

    let (code, out, _) = s.join_pausing(&[SESSION, &s.room], &|| s.take_up_but(Some("a1")));

    assert_eq!(code, EXIT_OK);
    assert!(out.contains(&format!("\n{}\n", not_known("a1"))), "{out}");
    let b2 = s.subagents_seat("b2");
    let joined = format!("\n  subagent {SESSION}/b2 has a seat there, run seat {b2}\n");
    assert!(out.contains(&joined), "{out}");
    assert_eq!(joins_refused(&s.p), [unread(1), waited()]);
}

/// I6: the record may name no run seat of a subagent that runs.
#[test]
fn a_subagent_with_no_run_seat_in_the_record_is_not_said_to_be_not_held() {
    let s = served_run(None);
    let ingested = s.store().ingested_runs().unwrap().remove(0);
    let run = store::IngestedRun {
        writer: WriterId::derive(&[1; 32]),
        agent_id: Some("c3".to_owned()),
        ..ingested
    };
    s.store().add_run(&run).unwrap();
    s.serve_subagent("a1");
    s.damage_marker_line("a1");

    let (_, out, _) = s.join(&[SESSION, &s.room, "--json"], true);

    let a1 = s.subagents_seat("a1");
    let want = [entry("a1", Some(a1), None), entry("c3", None, None)];
    assert_eq!(as_json(&out)["subagents"], json!(want));
    assert_eq!(joins_refused(&s.p), [unread(1), waited()]);
}

#[test]
fn an_ask_lists_a_subagent_that_joined_though_its_key_was_not_known_to_be_held() {
    let s = served_run(None);
    s.serve_subagent("a1");
    s.damage_marker_line("a1");

    let (_, out, _) = s.join(&[SESSION, &s.room, "--json"], true);

    let want = [entry("a1", Some(s.subagents_seat("a1")), None)];
    assert_eq!(as_json(&out)["subagents"], json!(want));
    assert!(joins_refused(&s.p).is_empty(), "no subagent is without one");
}

#[test]
fn a_listing_with_no_ask_counts_the_lines_that_may_be_a_subagents() {
    let s = served_run(None);
    s.join(&[SESSION, &s.room], true);
    s.serve_subagent("a1");
    s.damage_marker_line("a1");

    let (_, out, _) = s.join(&[SESSION, &s.room, "--json"], true);

    let want = [entry("a1", None, None)];
    assert_eq!(as_json(&out)["subagents"], json!(want));
    assert_eq!(joins_refused(&s.p), [unread(1)], "no wait timed out");
}

/// The lines of a start marker that name no writer say nothing of a
/// subagent whose key another line names.
#[test]
fn a_subagent_the_start_marker_names_is_held_whatever_another_line_says() {
    let s = served_run(None);
    s.serve_subagent("a1");
    s.serve_subagent("b2");
    s.damage_marker_line("b2");

    let (_, out, _) = s.join_pausing(&[SESSION, &s.room, "--json"], &|| {
        s.take_up_but(Some("a1"));
    });

    let b2 = s.subagents_seat("b2");
    let want = [entry("a1", None, true), entry("b2", Some(b2), None)];
    assert_eq!(as_json(&out)["subagents"], json!(want));
    assert_eq!(joins_refused(&s.p), [WAITED]);
}

#[test]
fn an_ask_lists_a_subagent_that_started_while_it_waited() {
    let s = served_run(None);
    let pause = || {
        s.serve_subagent("a1");
        s.take_up();
    };

    let (_, out, _) = s.join_pausing(&[SESSION, &s.room, "--json"], &pause);

    let want = [entry("a1", Some(s.subagents_seat("a1")), true)];
    assert_eq!(as_json(&out)["subagents"], json!(want));
}

#[test]
fn a_run_with_a_seat_in_the_room_lists_its_subagents_without_waiting() {
    let s = served_run(None);
    s.serve_subagent("a1");
    s.join(&[SESSION, &s.room], true);
    s.serve_subagent("b2");
    let (seat, a1) = (s.joined().0[0].seat, s.subagents_seat("a1"));
    let no_pause = || panic!("the command waited");

    let (code, out, _) = s.join_pausing(&[SESSION, &s.room], &no_pause);
    let (_, json, _) = s.join_pausing(&[SESSION, &s.room, "--json"], &no_pause);

    assert_eq!(code, EXIT_OK);
    let room = &s.room;
    assert_eq!(
        out,
        format!(
            "run {SESSION} already has a seat in room {room}, run seat {seat}\n  \
             subagent {SESSION}/a1 has a seat there, run seat {a1}\n  \
             subagent {SESSION}/b2 joins with it, but has not yet\n"
        )
    );
    let want = [entry("a1", Some(a1), true), entry("b2", None, true)];
    assert_eq!(as_json(&json)["subagents"], json!(want));
    assert_eq!(s.asks().len(), 1);
    assert!(joins_refused(&s.p).is_empty(), "nothing timed out");
}

#[test]
fn a_subagents_newest_seat_counts_until_a_server_holds_a_new_run_seat_of_it() {
    let s = served_run(None);
    let args = [SESSION, &s.room, "--json"];
    s.serve_subagent("a1");
    s.join(&args, true);
    let first = s.subagents_seat("a1");
    s.restart();

    let (_, out, _) = s.join(&args, true);

    let earlier = [entry("a1", Some(first), false)];
    assert_eq!(as_json(&out)["subagents"], json!(earlier));

    s.serve_subagent("a1");
    let (_, out, _) = s.join(&args, true);
    let waits = [entry("a1", None, true)];
    assert_eq!(as_json(&out)["subagents"], json!(waits), "its new one");

    s.take_up();
    let second = s.subagents_seat("a1");
    s.restart();
    let (_, out, _) = s.join(&args, true);
    let newest = [entry("a1", Some(second), false)];
    assert_eq!(as_json(&out)["subagents"], json!(newest));
}

#[test]
fn a_subagent_of_another_harness_session_is_not_listed() {
    let s = served_run(None);
    let path = transcript_in(&s.p.dir, "other", Some("a1"));
    ingest_into(&s.p, &path, &mut s.seats.borrow_mut());

    let (_, out, _) = s.join(&[SESSION, &s.room, "--json"], true);

    assert_eq!(s.store().ingested_runs().unwrap().len(), 2);
    assert_eq!(as_json(&out)["subagents"], json!([]));
}

#[test]
fn a_subagent_another_running_server_holds_counts_as_not_held() {
    let s = served_run(None);
    let path = transcript(&s.p.dir, Some("a1"));
    let mut elsewhere = RunSeats::default();
    ingest_into(&s.p, &path, &mut elsewhere);
    let _held = leave_marker_at(marker_named(&s.p, "01"), &path, &elsewhere);

    let (_, out, _) = s.join(&[SESSION, &s.room], true);

    assert!(out.contains(&format!("\n{}\n", not_held("a1"))), "{out}");
    assert!(joins_refused(&s.p).is_empty(), "nothing timed out");
}

#[test]
fn an_ask_shows_what_a_terminal_acts_on_in_a_subagents_name_as_placeholders() {
    let s = served_run(None);
    s.serve_subagent(HOSTILE);
    s.restart();

    let (_, out, _) = s.join(&[SESSION, &s.room], true);
    let (_, json, _) = s.join(&[SESSION, &s.room, "--json"], true);

    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[1..], [not_held(SHOWN).as_str(), COVERED]);
    let want = [entry(HOSTILE, None, false)];
    assert_eq!(as_json(&json)["subagents"], json!(want), "as recorded");
    assert!(!json.contains(acted_on), "{json:?}");
}

#[test]
fn a_subagents_line_shows_its_name_with_placeholders_whatever_it_says() {
    let seat = SeatId::derive(&RoomId::parse(&"0".repeat(64)).unwrap(), &[1; 32]);
    for (seat, key_held) in [
        (Some(seat), Some(true)),
        (None, Some(true)),
        (None, Some(false)),
        (None, None),
    ] {
        let run = HOSTILE.to_owned();
        let text = Subagent {
            run,
            seat,
            key_held,
        }
        .text();

        let start = format!("  subagent {SHOWN} ");
        assert!(text.starts_with(&start), "{text:?}");
    }
}
