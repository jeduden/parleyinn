//! Purges over the create room acts of rooms the principal created and
//! of the personal room (ADM-07, LANE-35).

use super::*;

/// The device seat of a room the fixture's node creates.
fn created(f: &mut Fixture) -> StoredSeat {
    f.node
        .create_room(&f.home, &mut f.store, "the release", &mut OsEntropy)
        .unwrap()
}

/// ADM-07, LANE-35: the title is the principal's text and goes; the room
/// id and the nonce it derives from stay in the tombstone.
#[test]
fn a_room_and_an_author_scope_take_a_created_rooms_act_and_keep_its_room_and_nonce() {
    let mut f = fixture();
    let seat = created(&mut f);
    let stored = f.store.event(Address::new(seat.writer, Seq::FIRST));
    let act = stored.unwrap().unwrap().content.unwrap();

    for scope in [Scope::Room(seat.room), Scope::Author(seat.seat)] {
        let got = selected(&f, &scope);

        assert_eq!(ranges(&got), [(1, 1)], "{scope:?}");
        assert!(got.kept.is_empty(), "{scope:?}");
        let kept = KeptAct {
            seq: Seq::FIRST,
            provenance: Provenance::Operator,
            fields: json!({"room": act["room"], "nonce": act["nonce"]}),
        };
        assert_eq!(got.plans[0].tombstone.acts, [kept], "{scope:?}");
    }
}

/// The personal room's create room act holds no text, and verification
/// reads it where it lies.
#[test]
fn a_room_and_an_author_scope_leave_the_personal_rooms_create_room_act_in_place() {
    let mut f = fixture();
    take(&mut f, &pin_add("r"));
    let device = f.store.seat(f.node.device_writer()).unwrap().unwrap();
    let act = Address::new(device.writer, seq(2));

    for scope in [Scope::Room(device.room), Scope::Author(device.seat)] {
        let got = selected(&f, &scope);

        let kept = Refusal::Kept {
            address: act,
            kind: EventKind::CreateRoom,
        };
        assert!(got.kept.contains(&kept), "{scope:?}");
        let covered = got.plans.iter().any(|p| p.tombstone.covers(act));
        assert!(!covered, "{scope:?}");
    }
}

#[test]
fn a_range_a_writer_and_a_class_scope_still_keep_a_created_rooms_act() {
    let mut f = fixture();
    let seat = created(&mut f);
    let kept = Refusal::Kept {
        address: Address::new(seat.writer, Seq::FIRST),
        kind: EventKind::CreateRoom,
    };

    let range = plan(&f.store, seat.writer, seq(1), seq(1), &Reason::Purged).unwrap();

    assert_eq!(range, Planned::Refused(vec![kept.clone()]));
    for scope in [
        Scope::Writer(seat.writer),
        Scope::Provenance(Provenance::Operator),
    ] {
        let Selected::Refused(why) = select(&f.store, &scope).unwrap() else {
            panic!("{scope:?} took a create room act");
        };
        assert!(why.contains(&kept), "{scope:?}");
    }
}

/// ADM-06: a purge erases a created room's title, and nothing of the
/// personal room's create room act, which holds no text.
#[test]
fn a_scope_takes_a_create_room_act_only_where_it_holds_text() {
    let mut f = fixture();
    let seat = created(&mut f);
    let device = f.node.device_writer();
    // The device seat's log holds the key event, then the act.
    let act = Reinstate {
        writer: device,
        first: seq(2),
        last: seq(2),
    };
    let title = Reinstate {
        writer: seat.writer,
        first: Seq::FIRST,
        last: Seq::FIRST,
    };
    let personal = Scope::Room(f.node.personal_room());

    assert!(!takes(&f.store, &personal, &[act]).unwrap());
    assert!(takes(&f.store, &Scope::Room(seat.room), &[title]).unwrap());
}

/// A tombstone keeps a create room act beside principal acts, and what
/// reads principal acts reads none of it.
#[test]
fn a_purged_create_room_act_is_read_as_no_principal_act() {
    let mut f = fixture();
    let seat = created(&mut f);
    let act = pin_add(&seat.room.to_string());
    let pin = crate::act::record_in(&mut f.store, seat.writer, &act, &[], &mut OsEntropy).unwrap();
    let got = selected(&f, &Scope::Room(seat.room));
    assert_eq!(got.plans[0].tombstone.acts.len(), 2);
    carry_out(&mut f.store, &f.node, &got.plans, None, &[], &mut OsEntropy).unwrap();

    let acts = kept::acts(&f.store, &[f.node.device_writer()], seat.writer).unwrap();

    let seqs: Vec<Seq> = acts.iter().map(|(seq, _)| *seq).collect();
    assert_eq!(seqs, [pin.seq]);
}

/// An event is a principal act by its kind, which a purge leaves in its
/// chained header, whatever a tombstone keeps of it.
#[test]
fn a_kept_act_field_does_not_make_a_create_room_act_a_principal_act() {
    let mut f = fixture();
    let seat = created(&mut f);
    let mut got = selected(&f, &Scope::Room(seat.room));
    got.plans[0].tombstone.acts[0].fields["act"] = json!("pin_add");
    carry_out(&mut f.store, &f.node, &got.plans, None, &[], &mut OsEntropy).unwrap();

    let acts = kept::acts(&f.store, &[f.node.device_writer()], seat.writer).unwrap();

    assert!(acts.is_empty(), "{acts:?}");
}
