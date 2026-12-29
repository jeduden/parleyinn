use std::cell::Cell;

use super::*;
use crate::tests::joined::{Joining, RUN};

/// What a join request to the created room of `j` answers the run `run`,
/// `pause` run between two looks: the text, whether it is an error, and
/// what it noted.
fn request(j: &Joining, run: Option<&str>, pause: &dyn Fn()) -> (String, bool, Vec<Note>) {
    let server = j.server(RUN);
    let arguments = json!({"room": j.room().to_string()});
    let (text, is_error) = server.join_request(&arguments, run, pause);

    (text, is_error, server.take_notes())
}

/// A pause no join request may take.
fn no_pause() {
    panic!("the join request waited");
}

/// What a join request refused in `text` leaves, noted as `note`.
fn refused(text: &str, note: Note) -> (String, bool, Vec<Note>) {
    (text.to_owned(), true, vec![note])
}

#[test]
fn a_run_that_joined_the_room_is_told_the_seat_it_joined_with() {
    let mut j = Joining::new();
    let joined = j.joined();

    let (text, is_error, notes) = request(&j, Some(RUN), &no_pause);

    assert!(!is_error, "{text}");
    let said: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        said,
        json!({"room": j.room().to_string(), "seat": joined.seat.to_string()})
    );
    assert_eq!(notes, []);
}

#[test]
fn a_run_its_principal_did_not_ask_to_join_is_refused_at_once() {
    let mut j = Joining::new();
    let other = j.add_run("s2");
    j.ask(other.seat);
    let want = refused(NOT_ASKED, NOT_ASKED_FOR);

    assert_eq!(request(&j, Some(RUN), &no_pause), want);
    assert_eq!(request(&j, Some("unknown"), &no_pause), want);
}

/// The name of the run's subagent.
const SUBAGENT: &str = "s1/a1";

#[test]
fn a_subagent_that_joined_under_its_main_run_is_told_its_own_seat() {
    let mut j = Joining::new();
    let subagent = j.add_subagent(RUN, "a1");
    let main = j.joined();
    let joined = j.join_under(&subagent, &main);

    let (text, is_error, notes) = request(&j, Some(SUBAGENT), &no_pause);

    assert!(!is_error, "{text}");
    let said: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(said["seat"], joined.seat.to_string());
    assert_eq!(notes, []);
}

#[test]
fn a_subagents_join_request_waits_for_its_join_once_its_main_run_was_asked_for() {
    let mut j = Joining::new();
    let subagent = j.add_subagent(RUN, "a1");
    let main = j.run.clone();
    let ask = j.ask(main.seat);
    let other = std::cell::RefCell::new(j.reopened());
    let joined = Cell::new(None);
    let pause = || {
        if joined.get().is_none() {
            let main = other.borrow_mut().join(&main, &ask);
            let seat = other.borrow_mut().join_under(&subagent, &main).seat;
            joined.set(Some(seat));
        }
    };

    let (text, is_error, notes) = request(&j, Some(SUBAGENT), &pause);

    assert!(!is_error, "{text}");
    assert!(text.contains(&joined.get().unwrap().to_string()), "{text}");
    assert_eq!(notes, []);
}

#[test]
fn a_subagents_join_that_never_takes_effect_ends_its_request_after_its_looks() {
    let mut j = Joining::new();
    j.add_subagent(RUN, "a1");
    j.joined();
    let paused = Cell::new(0);

    let answer = request(&j, Some(SUBAGENT), &|| paused.set(paused.get() + 1));

    assert_eq!(answer, refused(NOT_YET, Note::JoinNotYet));
    assert_eq!(paused.get(), LOOKS - 1);
}

#[test]
fn a_subagent_whose_main_run_was_not_asked_for_is_refused_at_once() {
    let mut j = Joining::new();
    j.add_subagent(RUN, "a1");
    let other = j.add_run("s2");
    j.ask(other.seat);

    let answer = request(&j, Some(SUBAGENT), &no_pause);

    assert_eq!(answer, refused(SUBAGENT_NOT_ASKED, NOT_ASKED_FOR));
}

#[test]
fn a_subagent_whose_main_run_has_no_run_seat_is_refused_at_once() {
    let mut j = Joining::new();
    j.ask(j.run.seat);
    j.add_subagent("s3", "a1");

    let answer = request(&j, Some("s3/a1"), &no_pause);

    assert_eq!(answer, refused(SUBAGENT_NOT_ASKED, NOT_ASKED_FOR));
}

#[test]
fn a_subagent_is_refused_at_once_when_the_ask_named_its_main_runs_seat_of_a_stopped_server() {
    let mut j = Joining::new();
    j.add_subagent(RUN, "a1");
    j.joined();
    j.add_run(RUN);

    let answer = request(&j, Some(SUBAGENT), &no_pause);

    assert_eq!(answer, refused(SUBAGENT_NOT_ASKED, NOT_ASKED_FOR));
}

#[test]
fn an_ask_naming_the_seat_of_a_server_that_stopped_does_not_cover_the_run_now() {
    let mut j = Joining::new();
    j.joined();
    j.add_run(RUN);

    let answer = request(&j, Some(RUN), &no_pause);

    assert_eq!(answer, refused(NOT_ASKED, NOT_ASKED_FOR));
}

#[test]
fn a_join_request_waits_for_the_join_its_principal_asked_for() {
    let mut j = Joining::new();
    let run = j.run.clone();
    let ask = j.ask(run.seat);
    let other = std::cell::RefCell::new(j.reopened());
    let joined = Cell::new(None);
    let pause = || {
        if joined.get().is_none() {
            joined.set(Some(other.borrow_mut().join(&run, &ask).seat));
        }
    };

    let (text, is_error, notes) = request(&j, Some(RUN), &pause);

    assert!(!is_error, "{text}");
    assert!(text.contains(&joined.get().unwrap().to_string()), "{text}");
    assert_eq!(notes, []);
}

#[test]
fn a_join_request_whose_join_never_takes_effect_ends_after_its_looks_and_is_noted() {
    let mut j = Joining::new();
    j.ask(j.run.seat);
    let paused = Cell::new(0);

    let answer = request(&j, Some(RUN), &|| paused.set(paused.get() + 1));

    assert_eq!(answer, refused(NOT_YET, Note::JoinNotYet));
    assert_eq!(paused.get(), LOOKS - 1);
    assert_eq!(PAUSE * (LOOKS - 1), Duration::from_secs(2));
}

#[test]
fn a_run_has_a_seat_in_the_personal_room_without_asking() {
    let j = Joining::new();
    let server = j.server(RUN);
    let personal = j.node().personal_room.to_string();

    let (text, is_error) = server.join_request(&json!({"room": personal}), Some(RUN), &no_pause);

    assert!(!is_error, "{text}");
    let said: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        said,
        json!({"room": personal, "seat": j.run.seat.to_string()})
    );
}

#[test]
fn a_join_request_without_a_room_id_or_a_run_is_refused() {
    let j = Joining::new();
    let server = j.server(RUN);
    for arguments in [json!({}), json!({"room": 3}), json!({"room": "release"})] {
        let (text, is_error) = server.join_request(&arguments, Some(RUN), &no_pause);

        assert_eq!((text.as_str(), is_error), (NO_ROOM, true), "{arguments}");
        assert_eq!(server.take_notes(), [Note::JoinRefused("no room id")]);
    }

    let unserved = request(&j, None, &no_pause);

    assert_eq!(
        unserved,
        refused(NO_RUN, Note::JoinRefused("no run served"))
    );
}

#[test]
fn a_record_that_cannot_be_read_refuses_a_join_request_and_keeps_the_cause_for_the_log() {
    let mut j = Joining::new();
    j.joined();
    j.sql("ALTER TABLE ingested_runs RENAME TO moved");

    let (text, is_error, notes) = request(&j, Some(RUN), &no_pause);

    assert_eq!((text.as_str(), is_error), (UNREADABLE, true));
    let [Note::JoinUnread(cause)] = &notes[..] else {
        panic!("{notes:?}");
    };
    assert!(cause.contains("no such table: ingested_runs"), "{cause}");
}

/// I6: a join left out may be this run's, so it is not told as one that has
/// yet to take effect.
#[test]
fn a_join_request_with_a_join_that_cannot_be_read_back_is_refused_with_its_cause() {
    let mut j = Joining::new();
    j.joined();
    j.sql("UPDATE events SET content = '{' WHERE kind = 'join'");

    let (text, is_error, notes) = request(&j, Some(RUN), &|| ());

    assert_eq!((text.as_str(), is_error), (UNREADABLE, true));
    let [Note::JoinUnread(cause)] = &notes[..] else {
        panic!("{notes:?}");
    };
    assert!(cause.starts_with("a join cannot be read back"), "{cause}");
}

/// I6: a subagent has no seat in the room while its main run's join cannot
/// be read back, and its join request says why.
#[test]
fn a_subagents_join_request_whose_main_runs_join_cannot_be_read_is_refused_with_its_cause() {
    let mut j = Joining::new();
    let subagent = j.add_subagent(RUN, "a1");
    let main = j.joined();
    j.join_under(&subagent, &main);
    let writer = main.writer;
    j.sql(&format!(
        "UPDATE events SET content = '{{' WHERE writer = '{writer}'"
    ));

    let (text, is_error, notes) = request(&j, Some(SUBAGENT), &|| ());

    assert_eq!((text.as_str(), is_error), (UNREADABLE, true));
    assert!(
        matches!(&notes[..], [Note::JoinUnread(why)] if why.starts_with("a join cannot be read back")),
        "{notes:?}"
    );
}
