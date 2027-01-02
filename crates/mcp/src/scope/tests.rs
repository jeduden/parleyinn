use super::*;
use crate::tests::joined::{Joining, RUN};
use key::signing::PublicKey;
use record::event::{EventKind, Provenance};
use serde_json::json;
use store::{IngestedRun, NewEvent, SeatId, StoredSeat};
use testkit::TempDir;

fn room(n: u8) -> RoomId {
    RoomId::derive(&[n; 32], &[2; 16])
}

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

const NO_RUN: &str = "no run";

/// A node whose personal room is room `n`.
fn node(n: u8) -> ThisNode {
    ThisNode {
        device_key: PublicKey::from_bytes([9; 32]),
        personal_room: room(n),
    }
}

/// A store whose writer 1 is a seat in room 1 and writer 2 a seat in
/// room 2, both of the run `s1`, and writer 3 a seat in room 3 of
/// another run.
fn store(dir: &TempDir) -> Store {
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    for (n, run) in [(1, "s1"), (2, "s1"), (3, "s2")] {
        store
            .add_seat(&StoredSeat {
                writer: writer(n),
                seat: SeatId::derive(&room(n), writer(n).digest().as_bytes()),
                room: room(n),
                certificate: json!({}),
            })
            .unwrap();
        store
            .add_run(&IngestedRun {
                writer: writer(n),
                path: format!("/t/{run}.jsonl"),
                harness_session: run.to_owned(),
                agent_id: None,
            })
            .unwrap();
    }
    store
        .append(
            writer(1),
            &[NewEvent {
                kind: EventKind::TranscriptLine,
                provenance: Provenance::User,
                content: json!({"line": 1, "text": "x"}),
                commitment_key: store::CommitmentKey::from_bytes([1; 32]),
                transcript_timestamp: None,
            }],
        )
        .unwrap();
    store
}

/// `ids` in the order a scope keeps them.
fn sorted<T: Ord>(mut ids: Vec<T>) -> Vec<T> {
    ids.sort();
    ids
}

fn resolved(store: &Store, run: Option<&str>, arguments: &Value) -> Result<Scope, Refused> {
    resolved_at(node(1), store, run, arguments)
}

fn resolved_at(
    node: ThisNode,
    store: &Store,
    run: Option<&str>,
    arguments: &Value,
) -> Result<Scope, Refused> {
    let call = Call {
        store,
        node,
        run,
        any_held_room: false,
        joins_left_out: &RefCell::default(),
    };

    resolve(&call, arguments, None, NO_RUN)
}

/// The same for a server that serves any room this node holds, and an
/// address that names the room `named`.
fn reaching(
    store: &Store,
    run: Option<&str>,
    arguments: &Value,
    named: Option<RoomId>,
) -> Result<Scope, Refused> {
    let call = Call {
        store,
        node: node(1),
        run,
        any_held_room: true,
        joins_left_out: &RefCell::default(),
    };

    resolve(&call, arguments, named, NO_RUN)
}

#[test]
fn a_scope_is_run_unless_the_call_names_room_or_rooms() {
    assert_eq!(RecallScope::of(&json!({})), Ok(RecallScope::Run));
    assert_eq!(
        RecallScope::of(&json!({"scope": "run"})),
        Ok(RecallScope::Run)
    );
    assert_eq!(
        RecallScope::of(&json!({"scope": "room"})),
        Ok(RecallScope::Room)
    );
    assert_eq!(
        RecallScope::of(&json!({"scope": "rooms"})),
        Ok(RecallScope::Rooms)
    );
    assert_eq!(RecallScope::of(&json!({"scope": "world"})), Err(BAD_SCOPE));
    assert_eq!(RecallScope::of(&json!({"scope": 1})), Err(BAD_SCOPE));
    assert_eq!(
        [RecallScope::Run, RecallScope::Room, RecallScope::Rooms].map(RecallScope::as_str),
        ["run", "room", "rooms"]
    );
}

#[test]
fn a_server_serving_no_run_serves_the_personal_room_alone() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);

    let default = resolved(&store, None, &json!({"scope": "room"})).unwrap();
    let personal = resolved(
        &store,
        None,
        &json!({"scope": "room", "room": room(1).to_string()}),
    )
    .unwrap();

    assert_eq!(default.rooms, BTreeSet::from([room(1)]));
    assert_eq!(personal.rooms, BTreeSet::from([room(1)]));
    assert!(default.current.is_empty());
    assert_eq!(
        resolved(
            &store,
            None,
            &json!({"scope": "room", "room": room(3).to_string()})
        )
        .unwrap_err(),
        Refused::Text(ROOM_NEEDS_A_RUN)
    );
    assert_eq!(
        resolved(&store, None, &json!({})).unwrap_err(),
        Refused::Text(NO_RUN)
    );
    assert_eq!(
        resolved(&store, None, &json!({"scope": "rooms"})).unwrap_err(),
        Refused::Text(ROOMS_NEED_A_RUN)
    );
}

#[test]
fn a_server_of_any_held_room_serves_the_one_a_call_or_its_address_names() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);
    let scope = json!({"scope": "room"});
    let argued = json!({"scope": "room", "room": room(3).to_string()});

    let by_argument = reaching(&store, None, &argued, None).unwrap();
    let by_address = reaching(&store, None, &scope, Some(room(2))).unwrap();
    let by_both = reaching(&store, None, &argued, Some(room(3))).unwrap();
    let unnamed = reaching(&store, None, &scope, None).unwrap();

    assert_eq!(by_argument.rooms, BTreeSet::from([room(3)]));
    assert_eq!(by_address.rooms, BTreeSet::from([room(2)]));
    assert_eq!(by_both.rooms, BTreeSet::from([room(3)]));
    assert_eq!(
        unnamed.rooms,
        BTreeSet::from([room(1)]),
        "no room named is the personal room"
    );
    assert_eq!(
        reaching(&store, None, &argued, Some(room(2))).unwrap_err(),
        Refused::Text(ROOM_CONFLICT)
    );
}

#[test]
fn a_server_of_any_held_room_refuses_one_this_node_does_not_hold() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);
    let argued = json!({"scope": "room", "room": room(9).to_string()});

    let refused = reaching(&store, None, &argued, None).unwrap_err();

    assert_eq!(refused, Refused::Text(ROOM_NOT_HELD));
}

#[test]
fn a_server_of_any_held_room_widens_neither_run_nor_rooms_nor_the_call_of_a_run() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);
    let rooms = json!({"scope": "rooms"});
    let argued = json!({"scope": "room", "room": room(3).to_string()});

    assert_eq!(
        reaching(&store, None, &json!({}), Some(room(3))).unwrap_err(),
        Refused::Text(NO_RUN)
    );
    assert_eq!(
        reaching(&store, None, &rooms, Some(room(3))).unwrap_err(),
        Refused::Text(ROOMS_NEED_A_RUN)
    );
    assert_eq!(
        reaching(&store, Some("s1"), &argued, None).unwrap_err(),
        Refused::Text(NO_SEAT_IN_ROOM)
    );
    let run = reaching(&store, Some("s1"), &json!({}), None).unwrap();
    let every = reaching(&store, Some("s1"), &rooms, None).unwrap();
    assert_eq!(run.current, BTreeSet::from([writer(1), writer(2)]));
    assert_eq!(every.rooms, BTreeSet::from([room(1), room(2)]));
}

#[test]
fn a_run_serves_its_writers_its_rooms_and_nothing_else() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);

    let run = resolved(&store, Some("s1"), &json!({})).unwrap();
    let rooms = resolved(&store, Some("s1"), &json!({"scope": "rooms"})).unwrap();
    let room_two = resolved(
        &store,
        Some("s1"),
        &json!({"scope": "room", "room": room(2).to_string()}),
    )
    .unwrap();
    let lost = resolved(
        &store,
        Some("s1"),
        &json!({"scope": "room", "room": room(3).to_string()}),
    );

    assert_eq!(run.current, BTreeSet::from([writer(1), writer(2)]));
    assert_eq!(rooms.rooms, BTreeSet::from([room(1), room(2)]));
    assert_eq!(room_two.rooms, BTreeSet::from([room(2)]));
    assert_eq!(lost.unwrap_err(), Refused::Text(NO_SEAT_IN_ROOM));
    assert!(!run.extends() && rooms.extends() && room_two.extends());
}

#[test]
fn a_runs_scopes_reach_the_seat_it_joined_a_room_with() {
    let mut j = Joining::new();
    let other = j.add_run("s2");
    let personal = j.node().personal_room;
    let created = j.room();
    let in_created = json!({"scope": "room", "room": created.to_string()});
    let of = |j: &Joining, run: &str, arguments: &Value| {
        resolved_at(j.node(), &j.store, Some(run), arguments)
    };
    j.ask(j.run.seat);
    let asked = of(&j, RUN, &in_created).unwrap_err();
    assert_eq!(asked, Refused::Text(NO_SEAT_IN_ROOM), "an ask is no seat");

    let joined = j.joined();

    let run = of(&j, RUN, &json!({})).unwrap();
    let rooms = of(&j, RUN, &json!({"scope": "rooms"})).unwrap();
    let room = of(&j, RUN, &in_created).unwrap();
    assert_eq!(run.current, BTreeSet::from([j.run.writer, joined.writer]));
    assert!(run.covers(joined.writer, created) && !run.covers(j.created.writer, created));
    assert_eq!(rooms.rooms, BTreeSet::from([personal, created]));
    assert_eq!(room.rooms, BTreeSet::from([created]));
    let stranger = of(&j, "s2", &json!({"scope": "rooms"})).unwrap();
    assert_eq!(stranger.current, BTreeSet::from([other.writer]));
    assert_eq!(stranger.rooms, BTreeSet::from([personal]));
    assert_eq!(
        of(&j, "s2", &in_created).unwrap_err(),
        Refused::Text(NO_SEAT_IN_ROOM)
    );
}

#[test]
fn a_subagents_scopes_reach_the_room_it_joined_under_its_main_run() {
    let mut j = Joining::new();
    let subagent = j.add_subagent(RUN, "a1");
    let main = j.joined();
    let name = format!("{RUN}/a1");
    let (personal, created) = (j.node().personal_room, j.room());
    let in_created = json!({"scope": "room", "room": created.to_string()});
    let of =
        |j: &Joining, arguments: &Value| resolved_at(j.node(), &j.store, Some(&name), arguments);
    let alone = of(&j, &in_created).unwrap_err();
    assert_eq!(
        alone,
        Refused::Text(NO_SEAT_IN_ROOM),
        "its main run's is none"
    );

    let joined = j.join_under(&subagent, &main);

    let run = of(&j, &json!({})).unwrap();
    let rooms = of(&j, &json!({"scope": "rooms"})).unwrap();
    let room = of(&j, &in_created).unwrap();
    assert_eq!(
        run.current,
        BTreeSet::from([subagent.writer, joined.writer])
    );
    assert!(room.covers(joined.writer, created) && rooms.covers(main.writer, created));
    assert_eq!(room.rooms, BTreeSet::from([created]));
    assert_eq!(rooms.rooms, BTreeSet::from([personal, created]));
}

#[test]
fn joins_that_cannot_be_read_refuse_the_call_as_unreadable() {
    let mut j = Joining::new();
    let joined = j.joined().writer;
    j.sql(&format!(
        "UPDATE seats SET certificate = '{{' WHERE writer = '{joined}'"
    ));

    let refused = resolved_at(j.node(), &j.store, Some(RUN), &json!({}));

    let why = "the store is corrupt: seat certificate";
    assert_eq!(refused.unwrap_err(), Refused::Unreadable(why.to_owned()));
}

#[test]
fn a_run_ingest_never_recorded_still_has_its_personal_room() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);

    let room_scope = resolved(&store, Some("new"), &json!({"scope": "room"})).unwrap();
    let rooms = resolved(&store, Some("new"), &json!({"scope": "rooms"})).unwrap();

    assert_eq!(room_scope.rooms, BTreeSet::from([room(1)]));
    assert_eq!(rooms.rooms, BTreeSet::from([room(1)]));
    assert!(room_scope.current.is_empty());
}

#[test]
fn the_room_argument_is_a_room_id_and_agrees_with_the_room_an_address_names() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);
    let call = Call {
        store: &store,
        node: node(1),
        run: None,
        any_held_room: false,
        joins_left_out: &RefCell::default(),
    };
    let scope = json!({"scope": "room"});

    for bad in [json!({"room": "x"}), json!({"room": 3})] {
        let mut arguments = scope.clone();
        arguments["room"] = bad["room"].clone();
        assert_eq!(
            resolve(&call, &arguments, None, NO_RUN).unwrap_err(),
            Refused::Text(BAD_ROOM)
        );
    }
    let mut arguments = scope.clone();
    arguments["room"] = json!(room(2).to_string());
    assert_eq!(
        resolve(&call, &arguments, Some(room(3)), NO_RUN).unwrap_err(),
        Refused::Text(ROOM_CONFLICT)
    );
    // A server serving no run serves its personal room alone.
    let left_out = RefCell::default();
    let at = |personal: u8| Call {
        store: &store,
        node: node(personal),
        run: None,
        any_held_room: false,
        joins_left_out: &left_out,
    };
    let named = resolve(&at(3), &scope, Some(room(3)), NO_RUN).unwrap();
    assert_eq!(named.rooms, BTreeSet::from([room(3)]));
    let agreeing = resolve(&at(2), &arguments, Some(room(2)), NO_RUN).unwrap();
    assert_eq!(agreeing.rooms, BTreeSet::from([room(2)]));
    assert_eq!(
        resolve(&call, &scope, Some(room(3)), NO_RUN).unwrap_err(),
        Refused::Text(ROOM_NEEDS_A_RUN)
    );
}

#[test]
fn an_unreadable_record_is_a_refusal_of_its_own() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);
    rusqlite::Connection::open(dir.path().join("store.db"))
        .unwrap()
        .execute("ALTER TABLE ingested_runs RENAME TO moved", [])
        .unwrap();

    let refused = resolved(&store, Some("s1"), &json!({})).unwrap_err();

    let why = "the store: no such table: ingested_runs";
    assert_eq!(refused, Refused::Unreadable(why.to_owned()));
    assert_eq!(Refused::from("fixed"), Refused::Text("fixed"));
}

#[test]
fn seats_that_cannot_be_read_are_refused_as_unreadable() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);
    rusqlite::Connection::open(dir.path().join("store.db"))
        .unwrap()
        .execute("ALTER TABLE seats RENAME TO moved", [])
        .unwrap();
    let argued = json!({"scope": "room", "room": room(3).to_string()});

    let refused = reaching(&store, None, &argued, None).unwrap_err();

    let Refused::Unreadable(cause) = refused else {
        panic!("{refused:?}");
    };
    assert!(cause.contains("no such table"), "{cause}");
}

#[test]
fn a_scope_covers_the_writers_of_the_run_or_the_rooms_it_reaches() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);
    let run = resolved(&store, Some("s1"), &json!({})).unwrap();
    let rooms = resolved(&store, Some("s1"), &json!({"scope": "rooms"})).unwrap();

    assert!(run.covers(writer(1), room(1)));
    assert!(run.covers(writer(2), room(2)));
    assert!(!run.covers(writer(3), room(3)));
    assert!(
        rooms.covers(writer(3), room(1)),
        "a room covers any writer in it"
    );
    assert!(!rooms.covers(writer(1), room(3)));
    assert!(run.is_current(writer(1)) && !run.is_current(writer(3)));
}

#[test]
fn what_a_scope_reaches_is_its_writers_or_its_rooms() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);
    let run = resolved(&store, Some("s1"), &json!({})).unwrap();
    let rooms = resolved(&store, Some("s1"), &json!({"scope": "rooms"})).unwrap();

    assert_eq!(
        run.reach(),
        RecallReach::Writers(sorted(vec![writer(1), writer(2)]))
    );
    assert_eq!(
        rooms.reach(),
        RecallReach::Rooms(sorted(vec![room(1), room(2)]))
    );
}

#[test]
fn a_search_is_limited_to_the_run_and_never_to_everything() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);
    let run = resolved(&store, Some("s1"), &json!({})).unwrap();
    let nobody = resolved(&store, Some("new"), &json!({})).unwrap();
    let rooms = resolved(&store, Some("s1"), &json!({"scope": "rooms"})).unwrap();
    let room_scope = resolved(&store, None, &json!({"scope": "room"})).unwrap();

    assert_eq!(
        run.limits(None),
        Some((vec![], sorted(vec![writer(1), writer(2)])))
    );
    assert_eq!(run.limits(Some(writer(2))), Some((vec![], vec![writer(2)])));
    assert_eq!(run.limits(Some(writer(3))), None);
    assert_eq!(nobody.limits(None), None);
    assert_eq!(nobody.limits(Some(writer(1))), None);
    assert_eq!(
        rooms.limits(None),
        Some((sorted(vec![room(1), room(2)]), vec![]))
    );
    assert_eq!(
        rooms.limits(Some(writer(1))),
        Some((sorted(vec![room(1), room(2)]), vec![writer(1)]))
    );
    assert_eq!(room_scope.limits(None), Some((vec![room(1)], vec![])));
}

#[test]
fn a_room_scope_with_no_room_reaches_nothing() {
    let none = Scope {
        name: RecallScope::Rooms,
        current: BTreeSet::new(),
        rooms: BTreeSet::new(),
    };

    assert_eq!(none.limits(None), None);
}

#[test]
fn a_run_s_rooms_are_told_whatever_scope_its_call_was_resolved_to() {
    let dir = TempDir::new().unwrap();
    let store = store(&dir);
    let left_out = RefCell::default();
    let call = |run| Call {
        store: &store,
        node: node(1),
        run,
        any_held_room: false,
        joins_left_out: &left_out,
    };
    let of_run = call(Some("s1"));
    let bound = resolve(&of_run, &json!({"scope": "room"}), None, NO_RUN).unwrap();
    let unbound = resolve(&call(None), &json!({"scope": "room"}), None, NO_RUN).unwrap();

    let rooms = of_run.rooms_of(&bound).unwrap();

    assert_eq!(rooms, BTreeSet::from([room(1), room(2)]));
    let personal = call(None).rooms_of(&unbound).unwrap();
    assert_eq!(personal, BTreeSet::from([room(1)]));
}
