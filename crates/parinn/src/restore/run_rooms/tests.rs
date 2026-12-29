use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use record::id::RoomId;

use super::super::tests::runs::{Runs, SESSION};
use super::*;

/// The rooms besides the personal one a block of [`SESSION`] at `at`
/// holds the pins of, and those whose pins it names alone.
fn rooms(runs: &Runs, at: At) -> (BTreeSet<RoomId>, BTreeSet<RoomId>) {
    rooms_of(runs, at, Some(SESSION))
}

/// [`rooms`], for a hook of `harness_session`.
fn rooms_of(
    runs: &Runs,
    at: At,
    harness_session: Option<&str>,
) -> (BTreeSet<RoomId>, BTreeSet<RoomId>) {
    let found = run_rooms(&runs.store, runs.node.this(), at, harness_session).unwrap();

    assert_eq!(found.joins_left_out, 0);
    let found = found.rooms;
    assert_eq!(found.personal, runs.node.personal_room());
    assert_eq!(found.earlier, BTreeSet::new());
    (found.seated, found.of_some_runs)
}

const NONE: BTreeSet<RoomId> = BTreeSet::new();

#[test]
fn a_harness_session_of_one_run_has_that_run_s_rooms_at_every_restore_point() {
    let mut runs = Runs::new();
    let (main, room, unjoined) = (runs.run(SESSION, None), runs.room(), runs.room());
    assert_eq!(rooms(&runs, At::Compaction), (NONE, NONE));

    let joined = runs.join(&main, &room);

    for at in [At::Compaction, At::Start, At::Prompt] {
        assert_eq!(rooms(&runs, at), ([joined].into(), NONE), "{at:?}");
    }
    assert_ne!(joined, unjoined.room);
}

#[test]
fn a_run_has_the_rooms_it_joined_under_each_of_its_mcp_servers() {
    let mut runs = Runs::new();
    let (first, second) = (runs.run(SESSION, None), runs.run(SESSION, None));
    let (one, other) = (runs.room(), runs.room());
    let joined = [runs.join(&first, &one), runs.join(&second, &other)];

    for at in [At::Compaction, At::Start] {
        assert_eq!(rooms(&runs, at), (joined.into(), NONE), "{at:?}");
    }
}

#[test]
fn a_start_and_a_prompt_are_of_the_main_run_whatever_its_subagents_joined() {
    let mut runs = Runs::new();
    let (main, subagent) = (runs.run(SESSION, None), runs.run(SESSION, Some("a1")));
    let (one, other) = (runs.room(), runs.room());
    let joined = [runs.join(&main, &one), runs.join(&main, &other)];
    runs.join_under(&main, &subagent, &other);

    for at in [At::Start, At::Prompt] {
        assert_eq!(rooms(&runs, at), (joined.into(), NONE), "{at:?}");
    }
}

#[test]
fn a_compaction_may_be_of_any_run_of_its_harness_session() {
    let mut runs = Runs::new();
    let main = runs.run(SESSION, None);
    let subagents = [runs.run(SESSION, Some("a1")), runs.run(SESSION, Some("a2"))];
    let room = runs.room();
    let joined = runs.join(&main, &room);
    assert_eq!(rooms(&runs, At::Compaction), (NONE, [joined].into()));

    for subagent in &subagents {
        runs.join_under(&main, subagent, &room);
    }
    assert_eq!(rooms(&runs, At::Compaction), ([joined].into(), NONE));

    // A subagent with no seat there does not qualify for its pins.
    runs.run(SESSION, Some("a3"));
    assert_eq!(rooms(&runs, At::Compaction), (NONE, [joined].into()));
}

/// The run joined one room under an earlier MCP server and another under
/// this one, under which its subagent started.
#[test]
fn a_subagent_has_no_seat_in_a_room_its_main_run_joined_under_an_earlier_server() {
    let mut runs = Runs::new();
    let (earlier, main) = (runs.run(SESSION, None), runs.run(SESSION, None));
    let subagent = runs.run(SESSION, Some("a1"));
    let (one, other) = (runs.room(), runs.room());
    let first = runs.join(&earlier, &one);
    let second = runs.join(&main, &other);
    runs.join_under(&main, &subagent, &other);

    let found = rooms(&runs, At::Compaction);

    assert_eq!(found, ([second].into(), [first].into()));
}

/// No join records this state any more, as a subagent joins only under its
/// main run's seat; it proves that the harness session a hook names is a
/// candidate run by itself, as [`candidate_runs`] has it.
#[test]
fn the_main_run_is_a_candidate_before_the_record_holds_it() {
    let mut runs = Runs::new();
    let (subagent, room) = (runs.run(SESSION, Some("a1")), runs.room());
    let joined = runs.join(&subagent, &room);

    assert_eq!(rooms(&runs, At::Compaction), (NONE, [joined].into()));
    assert_eq!(rooms(&runs, At::Start), (NONE, NONE));
}

#[test]
fn a_run_of_another_harness_session_is_no_candidate() {
    let mut runs = Runs::new();
    let (other, room) = (runs.run("s2", None), runs.room());
    let joined = runs.join(&other, &room);
    runs.run(SESSION, None);

    for name in [SESSION, "not in the record"] {
        let found = rooms_of(&runs, At::Compaction, Some(name));
        assert_eq!(found, (NONE, NONE), "{name}");
    }
    let control = rooms_of(&runs, At::Compaction, Some("s2"));
    assert_eq!(control, ([joined].into(), NONE));
}

#[test]
fn a_hook_that_names_no_harness_session_may_be_of_any_run() {
    let mut runs = Runs::new();
    let (main, theirs) = (runs.run(SESSION, None), runs.run("s2", None));
    let subagent = runs.run("s2", Some("a1"));
    let (one, other) = (runs.room(), runs.room());
    let joined = [runs.join(&main, &one), runs.join(&theirs, &other)];
    runs.join_under(&theirs, &subagent, &other);

    for at in [At::Compaction, At::Start, At::Prompt] {
        let found = rooms_of(&runs, at, None);
        assert_eq!(found, (NONE, joined.into()), "{at:?}");
    }
}

/// Writes an empty file at `path`, its directory made.
fn write(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "").unwrap();
}

/// The harness has started a subagent whose run ingest has not recorded:
/// the compaction may be its own, and it has joined no room.
#[test]
fn a_compaction_may_be_of_a_subagent_whose_transcript_ingest_has_not_reached() {
    let mut runs = Runs::new();
    let (main, room) = (runs.run(SESSION, None), runs.room());
    let joined = runs.join(&main, &room);
    let subagents = runs.transcript(SESSION, Some("a1"));
    let beside = subagents.with_file_name("agent-a1.meta.json");
    write(&beside);
    write(&runs.transcript("s2", Some("a1")));
    assert_eq!(rooms(&runs, At::Compaction), ([joined].into(), NONE));

    write(&subagents);

    assert_eq!(rooms(&runs, At::Compaction), (NONE, [joined].into()));
    for at in [At::Start, At::Prompt] {
        assert_eq!(rooms(&runs, at), ([joined].into(), NONE), "{at:?}");
    }
    // Once its run is in the record, that tells which rooms it joined.
    let subagent = runs.run(SESSION, Some("a1"));
    assert_eq!(rooms(&runs, At::Compaction), (NONE, [joined].into()));
    runs.join_under(&main, &subagent, &room);
    assert_eq!(rooms(&runs, At::Compaction), ([joined].into(), NONE));
}

#[test]
fn a_directory_of_subagents_that_cannot_be_listed_may_hide_one() {
    let mut runs = Runs::new();
    let (main, room) = (runs.run(SESSION, None), runs.room());
    let joined = runs.join(&main, &room);
    let subagents = runs.transcript(SESSION, Some("a1"));

    write(subagents.parent().unwrap());

    assert_eq!(rooms(&runs, At::Compaction), (NONE, [joined].into()));
    let unlisted = |at, name| {
        let found = run_rooms(&runs.store, runs.node.this(), at, name).unwrap();
        found.subagents_unlisted
    };
    assert_eq!(
        unlisted(At::Compaction, Some(SESSION)),
        1,
        "it is told (I6)"
    );
    assert_eq!(unlisted(At::Start, Some(SESSION)), 0);
    assert_eq!(unlisted(At::Compaction, None), 0, "it lists none (NFR-01)");
    runs.run("s2", None);
    let of_no_room = runs.transcript("s2", Some("a1"));
    write(of_no_room.parent().unwrap());
    let found = run_rooms(&runs.store, runs.node.this(), At::Compaction, Some("s2")).unwrap();
    assert_eq!(found.subagents_unlisted, 1, "of a run in no room too (I6)");
}

/// I6, I8: a join of a seat this node's device key did not certify is
/// counted when it cannot be read back, and its room is not named.
#[test]
fn an_unreadable_join_of_an_uncertified_seat_is_counted_and_names_no_room() {
    let mut runs = Runs::new();
    let (main, room) = (runs.run(SESSION, None), runs.room());
    runs.join(&main, &room);
    runs.damage_joins();
    runs.uncertify_joined_seats();

    let told = run_rooms(&runs.store, runs.node.this(), At::Compaction, Some(SESSION)).unwrap();

    assert_eq!(told.joins_left_out, 1);
    assert_eq!((told.rooms.seated, told.rooms.of_some_runs), (NONE, NONE));
}

/// I3: the room of a join left out may be the run's, so its pins are
/// named, unless the run has had a seat there by another join.
#[test]
fn a_join_that_cannot_be_read_back_is_counted_and_hides_no_other() {
    let mut runs = Runs::new();
    let (main, other) = (runs.run(SESSION, None), runs.run("s2", None));
    let (one, two) = (runs.room(), runs.room());
    runs.join(&other, &one);
    runs.damage_joins();
    let joined = runs.join(&main, &two);

    let found = |runs: &Runs| {
        run_rooms(&runs.store, runs.node.this(), At::Compaction, Some(SESSION)).unwrap()
    };

    let told = found(&runs);
    assert_eq!(told.joins_left_out, 1);
    assert_eq!(told.rooms.seated, [joined].into());
    assert_eq!(told.rooms.of_some_runs, [one.room].into());

    let both = [joined, runs.join(&main, &one)];
    let told = found(&runs);
    assert_eq!(
        (told.rooms.seated, told.rooms.of_some_runs),
        (both.into(), NONE)
    );
}
