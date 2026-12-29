//! A subagent's join under its harness session's main run's (LANE-23).

use super::*;

#[test]
fn a_subagents_join_names_its_main_runs_seat_and_is_recorded_with_no_request() {
    let mut f = fixture();
    let main = f.join(f.created.clone());
    let subagent = f.subagent();
    let of_main_run = f.events(f.run.writer);
    let key = SeatKey::mint(&mut OsEntropy).unwrap();

    let joined = record_under(
        &mut f.store,
        &f.node,
        &key,
        main.room,
        main.seat,
        subagent.seat,
        &mut OsEntropy,
    )
    .unwrap();

    let room = f.created.room;
    assert_eq!(
        joined,
        JoinedSeat {
            seat: SeatId::derive(&room, key.public().as_bytes()),
            writer: WriterId::derive(key.public().as_bytes()),
            room,
            personal_room_seat: subagent.seat,
            on: JoinedOn::MainRunSeat(main.seat),
        }
    );
    assert_eq!(
        f.events(joined.writer),
        [(
            EventKind::Join,
            Provenance::Assistant,
            json!({
                "room": room.to_string(),
                "personal_room_seat": subagent.seat.to_string(),
                "main_run_seat": main.seat.to_string(),
            }),
        )]
    );
    assert_eq!(f.events(subagent.writer), []);
    assert_eq!(f.events(f.run.writer), of_main_run);
    f.check_certified(&joined);
}

#[test]
fn a_subagents_joined_seat_derives_from_the_record_for_its_own_run_seat_alone() {
    let mut f = fixture();
    let main = f.join(f.created.clone());
    let subagent = f.subagent().seat;
    assert_eq!(f.joined_by(subagent), [], "it has none until it joins");

    let joined = f.join_under(&main, subagent);

    assert_eq!(f.joined_by(subagent), [joined]);
    assert_eq!(f.joined(), [main], "the main run has its own alone");
    let mut every = [main, joined];
    every.sort_by_key(|j| j.writer);
    let runs = [f.run.seat, subagent].into();
    let again = Node::find(&f.home, &f.store).unwrap();
    for this in [f.node.this(), again.this()] {
        assert_eq!(joined_seats(&f.store, this, &runs).unwrap().0, every);
    }
}

#[test]
fn a_subagents_join_naming_no_seat_a_run_joined_that_room_with_on_an_ask_adds_none() {
    let mut f = fixture();
    let other = f
        .node
        .create_room(&f.home, &mut f.store, "other", &mut OsEntropy)
        .unwrap();
    let (main, elsewhere) = (f.join(f.created.clone()), f.join(other));
    let (subagent, sibling) = (f.subagent().seat, f.subagent().seat);
    let sibling = f.join_under(&main, sibling).seat;
    let (room, run) = (main.room, f.run.seat);
    let ask = f.ask().address;
    let no_ask = Address::new(f.created.writer, Seq::new(99).unwrap());
    let own = |f: &Fixture| Fixture::certificate(f.node.device(), room, SeatKind::Run);
    let unasked = f.forge(&own(&f), content(room, run, no_ask));
    let stranger = DeviceKey::mint(&mut OsEntropy).unwrap();
    let stranger = Fixture::certificate(&stranger, room, SeatKind::Run);
    let uncertified = f.forge(&stranger, content(room, run, ask));
    let bad = [
        ("no seat", SeatId::derive(&room, &[7; 32])),
        ("the main run's personal-room seat", run),
        ("the main run's seat in another room", elsewhere.seat),
        ("this node's device seat in the room", f.created.seat),
        ("a seat whose join names no ask", unasked),
        ("another subagent's seat", sibling),
        ("a seat another device key certified", uncertified),
    ];
    let runs = [subagent].into();
    for (n, (named, seat)) in bad.into_iter().enumerate() {
        f.forge(&own(&f), content_under(room, subagent, seat));

        assert_eq!(f.joined_by(subagent), [], "{named}");
        let (_, left_out) = readable_joined_seats(&f.store, f.node.this(), &runs).unwrap();
        assert_eq!(
            left_out.len(),
            n + 1,
            "{named} is told (I6), no other run's is"
        );
        for join in &left_out {
            assert!(
                matches!(join, LeftOut::NoRunSeat(NoRunSeat::Unasked(at)) if at.seq == Seq::FIRST)
            );
            assert!(join.to_string().contains("nor a main run's seat"), "{join}");
            assert_eq!(join.room(), None, "it adds no room (I8)");
        }
    }

    let whole = f.forge(&own(&f), content_under(room, subagent, main.seat));
    let joined = f.joined_by(subagent);
    let joined: Vec<SeatId> = joined.iter().map(|j| j.seat).collect();
    assert_eq!(joined, [whole], "one naming such a seat does");
}

/// I3, I6: the main run's join is named with its room, so a caller
/// counts why the seat of its subagent is not found, and names the room's
/// pins.
#[test]
fn a_subagents_seat_is_not_found_while_its_main_runs_join_cannot_be_read_back() {
    let mut f = fixture();
    let main = f.join(f.created.clone());
    let subagent = f.subagent().seat;
    let joined = f.join_under(&main, subagent);
    assert_eq!(f.joined_by(subagent), [joined]);
    f.damage_join(main.writer);

    let of_subagent = readable_joined_seats(&f.store, f.node.this(), &[subagent].into());

    let (found, left_out) = of_subagent.unwrap();
    assert_eq!(found, []);
    let [
        LeftOut::Unreadable { room, .. },
        LeftOut::NoRunSeat(NoRunSeat::Unasked(under)),
    ] = &left_out[..]
    else {
        panic!("{left_out:?}");
    };
    assert_eq!(*room, main.room);
    assert_eq!(*under, Address::new(joined.writer, Seq::FIRST));
}

/// Records the fixture's run and a new subagent of it as ingest holds
/// them, and gives the writers of the seats both joined a room with, and
/// the subagent's run seat in the personal room.
fn both_joined(f: &mut Fixture) -> (WriterId, WriterId, StoredSeat) {
    let subagent = f.subagent();
    for (writer, agent) in [(f.run.writer, None), (subagent.writer, Some("a1"))] {
        let run = store::IngestedRun {
            writer,
            path: format!("/t/{writer}.jsonl"),
            harness_session: "s1".to_owned(),
            agent_id: agent.map(str::to_owned),
        };
        f.store.add_run(&run).unwrap();
    }
    let main = f.join(f.created.clone());
    let under = f.join_under(&main, subagent.seat);

    (main.writer, under.writer, subagent)
}

/// I5: a subagent's name covers all it wrote, in whichever room, and none
/// of its main run's.
#[test]
fn a_subagents_joined_seat_has_the_subagents_name_and_its_main_runs_seat_the_main_runs() {
    let mut f = fixture();
    let (main, under, subagent) = both_joined(&mut f);

    let names = run_names(&f.store).unwrap();

    let named = [
        (f.run.writer, "s1"),
        (main, "s1"),
        (subagent.writer, "s1/a1"),
        (under, "s1/a1"),
    ];
    assert_eq!(names, named.map(|(w, n)| (w, n.to_owned())).into());
}

/// A seat a subagent joined a room with adds no run to those whose
/// residual risks are open, once its run seat is among those counted.
#[test]
fn a_subagents_joined_seat_is_one_its_own_run_seat_joined_with() {
    let mut f = fixture();
    let (main, under, subagent) = both_joined(&mut f);
    let of = |seats: &[StoredSeat]| joined_by_runs_among(&f.store, seats).unwrap();

    let both = [f.run.clone(), subagent.clone()];
    assert_eq!(of(&both), ([main, under].into(), 0));
    assert_eq!(of(&both[1..]), ([under].into(), 0), "by its own run seat");
    assert_eq!(of(&both[..1]), ([main].into(), 0), "not by its main run's");
    let open = crate::act::open_residual_risks(&f.store).unwrap().runs;
    let runs = BTreeSet::from([f.run.writer, subagent.writer]);
    assert_eq!(BTreeSet::from_iter(open), runs);
}
