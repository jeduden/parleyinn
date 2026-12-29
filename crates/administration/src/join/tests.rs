use std::mem::MaybeUninit;

use key::KeyError;
use key::random::OsEntropy;
use key::signing::DeviceKey;
use record::id::Seq;
use testkit::TempDir;

use super::*;
use crate::act::{Act, event};
use crate::home::Home;
use crate::purge::{Scope, Selected, carry_out, select};

/// A node with one run, its run seat in the personal room, and one room
/// its principal created.
struct Fixture {
    _dir: TempDir,
    home: Home,
    store: Store,
    node: Node,
    run: StoredSeat,
    created: StoredSeat,
}

fn fixture() -> Fixture {
    let dir = TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let run = node
        .certify_run_seat(&mut store, &key, &mut OsEntropy)
        .unwrap();
    let created = node
        .create_room(&home, &mut store, "release", &mut OsEntropy)
        .unwrap();

    Fixture {
        _dir: dir,
        home,
        store,
        node,
        run,
        created,
    }
}

impl Fixture {
    /// Records, in `writer`, an ask for the run seat `seat` to join
    /// `room`, whether or not an ask may be there.
    fn ask_in(&mut self, writer: WriterId, room: RoomId, seat: SeatId) -> Address {
        let ask = Act::JoinAsk {
            room,
            personal_room_seat: seat,
        };

        self.append(writer, &ask)
    }

    fn append(&mut self, writer: WriterId, act: &Act) -> Address {
        let event = event(act, &mut OsEntropy).unwrap();

        self.store.append(writer, &[event]).unwrap()[0]
    }

    /// The ask for the run to join the created room, as a principal
    /// takes it.
    fn ask(&mut self) -> Ask {
        let address = self.ask_in(self.created.writer, self.created.room, self.run.seat);

        ask_at(&self.store, self.node.this(), address)
            .unwrap()
            .unwrap()
    }

    /// The run's join to the room of the device seat `device`, asked for
    /// and recorded.
    fn join(&mut self, device: StoredSeat) -> JoinedSeat {
        let address = self.ask_in(device.writer, device.room, self.run.seat);
        let ask = ask_at(&self.store, self.node.this(), address).unwrap();
        let key = SeatKey::mint(&mut OsEntropy).unwrap();
        let (store, node, run) = (&mut self.store, &self.node, self.run.writer);

        record(store, node, &key, run, &ask.unwrap(), &mut OsEntropy).unwrap()
    }

    /// The seats the run joined with.
    fn joined(&self) -> Vec<JoinedSeat> {
        joined_seats(&self.store, self.node.this(), &[self.run.seat].into())
            .unwrap()
            .0
    }

    /// Records a seat under `cert` whose writer begins with a join of
    /// `content`.
    fn forge(&mut self, cert: &SeatCertificate, content: Value) {
        let seat = seat_record(cert);
        let join = new_event([1; 32], EventKind::Join, Provenance::Assistant, content);
        let appends = [(seat.writer, &[join][..])];
        self.store
            .add_seat_and_append_each(&seat, &appends)
            .unwrap();
    }

    /// Damages the content of the join `writer` begins with.
    fn damage_join(&self, writer: WriterId) {
        let damage = "UPDATE events SET content = '{' WHERE writer = ?1 AND kind = 'join'";
        let conn = rusqlite::Connection::open(self.home.store()).unwrap();
        assert_eq!(conn.execute(damage, [writer.to_string()]).unwrap(), 1);
    }

    /// A seat certificate of `device` for a new seat of `kind` in `room`.
    fn certificate(device: &DeviceKey, room: RoomId, kind: SeatKind) -> SeatCertificate {
        let key = SeatKey::mint(&mut OsEntropy).unwrap();

        SeatCertificate::issue(device, &key, room, kind, false).unwrap()
    }
}

struct Dry;

impl Entropy for Dry {
    fn fill<'b>(&mut self, _: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], KeyError> {
        Err(KeyError::Entropy("no entropy".to_owned()))
    }
}

#[test]
fn a_join_is_recorded_as_a_request_the_seats_first_event_and_its_certificate() {
    let mut f = fixture();
    let ask = f.ask();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();

    let joined = record(
        &mut f.store,
        &f.node,
        &key,
        f.run.writer,
        &ask,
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
            personal_room_seat: f.run.seat,
            ask: ask.address,
        }
    );
    let events = |writer| -> Vec<(EventKind, Provenance, Value)> {
        let log = f.store.log(writer).unwrap();
        let read = |s: store::Stored| {
            let header = s.link.header;
            (header.kind, header.provenance, s.content.unwrap())
        };
        log.into_iter().map(read).collect()
    };
    let at = ask.address.to_string();
    assert_eq!(
        events(f.run.writer),
        [(
            EventKind::JoinRequest,
            Provenance::Assistant,
            json!({"room": room.to_string(), "join_ask": at}),
        )]
    );
    assert_eq!(
        events(joined.writer),
        [(
            EventKind::Join,
            Provenance::Assistant,
            json!({
                "room": room.to_string(),
                "personal_room_seat": f.run.seat.to_string(),
                "join_ask": at,
            }),
        )]
    );
    let device = events(f.node.device_writer());
    let (kind, provenance, content) = device.last().unwrap();
    assert_eq!(
        (kind, provenance),
        (&EventKind::CertificateRecord, &Provenance::Structural)
    );
    assert_eq!(content["seat"], json!(joined.seat.to_string()));
    let seat = f.store.seat(joined.writer).unwrap().unwrap();
    let cert = SeatCertificate::from_value(&seat.certificate).unwrap();
    assert_eq!(
        (cert.seat_kind, cert.ingest_seat, cert.certifying_key),
        (SeatKind::Run, false, f.node.device().public())
    );
    let open = f.store.open_segments().unwrap();
    assert!(open.is_empty(), "each segment closes (REC-19): {open:?}");
    crate::verify::verify(&f.store, &f.node.device().public()).unwrap();
}

#[test]
fn a_runs_joined_seats_derive_from_the_record_alone() {
    let mut f = fixture();
    assert_eq!(f.joined(), []);
    let ask = f.ask();
    assert_eq!(f.joined(), [], "an ask is no join");
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let run = f.run.writer;
    let joined = record(&mut f.store, &f.node, &key, run, &ask, &mut OsEntropy).unwrap();

    assert_eq!(f.joined(), [joined]);
    let other = SeatId::derive(&f.created.room, &[7; 32]);
    let of = |seats: &[SeatId]| {
        let seats = seats.iter().copied().collect();
        joined_seats(&f.store, f.node.this(), &seats).unwrap().0
    };
    assert_eq!(of(&[other]), []);
    assert_eq!(of(&[]), []);
    assert_eq!(of(&[other, f.run.seat]), [joined]);
    let again = Node::find(&f.home, &f.store).unwrap();
    let (found, _) = joined_seats(&f.store, again.this(), &[f.run.seat].into()).unwrap();
    assert_eq!(found, [joined], "a later start derives the same");
}

#[test]
fn the_seat_a_run_joined_a_room_with_is_the_one_its_join_there_names() {
    let mut f = fixture();
    let ask = f.ask();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let (run, room) = (f.run.writer, f.created.room);
    let other = SeatId::derive(&room, &[7; 32]);
    let seat_in = |f: &Fixture, room, seat| {
        let (found, left_out) = joined_seat(&f.store, f.node.this(), room, seat).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        found.map(|j| j.seat)
    };
    assert_eq!(seat_in(&f, room, f.run.seat), None);

    let joined = record(&mut f.store, &f.node, &key, run, &ask, &mut OsEntropy).unwrap();

    assert_eq!(seat_in(&f, room, f.run.seat), Some(joined.seat));
    assert_eq!(seat_in(&f, room, other), None);
    assert_eq!(seat_in(&f, f.node.personal_room(), f.run.seat), None);
}

#[test]
fn a_runs_newest_personal_room_seat_passes_an_ingest_seat_over() {
    let mut f = fixture();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let newer = f
        .node
        .certify_run_seat(&mut f.store, &key, &mut OsEntropy)
        .unwrap();
    let ingest = f
        .node
        .certify_ingest_seat(&f.home, &mut f.store, &mut OsEntropy)
        .unwrap();
    let nobody = WriterId::derive(&[9; 32]);
    let newest_of =
        |writers: &[WriterId]| newest_personal_room_seat(&f.store, f.node.this(), writers).unwrap();

    let (run, newest) = (f.run.writer, newer.writer);
    assert_eq!(newest_of(&[run, newest, ingest.writer]), Some(newer.seat));
    assert_eq!(
        newest_of(&[newest, run, nobody]),
        Some(newer.seat),
        "by the device seat's log, not by the order given (I10)"
    );
    assert_eq!(newest_of(&[run, nobody]), Some(f.run.seat));
    assert_eq!(newest_of(&[ingest.writer, f.created.writer]), None);
    assert_eq!(newest_of(&[]), None);
    let other = ThisNode {
        device_key: DeviceKey::mint(&mut OsEntropy).unwrap().public(),
        ..f.node.this()
    };
    let of_another = newest_personal_room_seat(&f.store, other, &[run]).unwrap();
    assert_eq!(of_another, None, "its device key certified none (I8)");
}

#[test]
fn a_join_no_random_bytes_can_be_drawn_for_records_nothing() {
    let mut f = fixture();
    let ask = f.ask();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let run = f.run.writer;
    let before = f.store.seats().unwrap();

    let failed = record(&mut f.store, &f.node, &key, run, &ask, &mut Dry);

    assert!(matches!(failed, Err(AdminError::Key(_))), "{failed:?}");
    assert_eq!(f.store.seats().unwrap(), before);
    assert!(f.store.log(run).unwrap().is_empty());
    assert_eq!(f.joined(), []);
}

/// What a join says: its content when it names `room`, the run seat
/// `seat` and the ask at `ask`.
fn content(room: RoomId, seat: SeatId, ask: Address) -> Value {
    json!({
        "room": room.to_string(),
        "personal_room_seat": seat.to_string(),
        "join_ask": ask.to_string(),
    })
}

#[test]
fn a_join_naming_no_ask_of_this_nodes_principal_for_that_run_and_room_adds_no_room() {
    let mut f = fixture();
    let (room, seat) = (f.created.room, f.run.seat);
    let other = f
        .node
        .create_room(&f.home, &mut f.store, "other", &mut OsEntropy)
        .unwrap();
    let stranger = SeatId::derive(&room, &[7; 32]);
    let act = Act::CaptureOff;
    let asks = [
        f.ask_in(f.node.device_writer(), room, seat),
        f.ask_in(f.created.writer, other.room, seat),
        f.ask_in(f.created.writer, room, stranger),
        f.ask_in(other.writer, room, seat),
        f.ask_in(f.run.writer, room, seat),
        f.append(f.created.writer, &act),
        Address::new(f.created.writer, Seq::new(99).unwrap()),
        Address::new(f.created.writer, Seq::FIRST),
    ];
    for ask in asks {
        let cert = Fixture::certificate(f.node.device(), room, SeatKind::Run);
        f.forge(&cert, content(room, seat, ask));
    }

    assert_eq!(f.joined(), []);
    let runs = [f.run.seat].into();
    let (_, left_out) = readable_joined_seats(&f.store, f.node.this(), &runs).unwrap();
    assert_eq!(left_out.len(), asks.len(), "each is told (I6)");
    for join in &left_out {
        assert!(matches!(join, LeftOut::NoRunSeat(NoRunSeat::Unasked(at)) if at.seq == Seq::FIRST));
        assert!(join.to_string().contains("names no ask"), "{join}");
        assert_eq!(join.room(), None, "it adds no room (I8)");
    }
}

/// I8: a device seat in the run's room that another node's device key
/// certified takes no ask of this node's principal.
#[test]
fn an_ask_in_a_device_seat_a_peers_device_key_certified_is_none() {
    let mut f = fixture();
    let peer = DeviceKey::mint(&mut OsEntropy).unwrap();
    let cert = Fixture::certificate(&peer, f.created.room, SeatKind::Device);
    let seat = seat_record(&cert);
    f.store.add_seat(&seat).unwrap();
    let (room, run) = (f.created.room, f.run.seat);

    let address = f.ask_in(seat.writer, room, run);

    assert_eq!(ask_at(&f.store, f.node.this(), address).unwrap(), None);
    assert!(!is_asked(&f.store, f.node.this(), room, run).unwrap());
    f.ask();
    assert!(is_asked(&f.store, f.node.this(), room, run).unwrap());
}

#[test]
fn a_join_that_does_not_read_or_names_another_room_adds_none() {
    let mut f = fixture();
    let ask = f.ask().address;
    let (room, seat) = (f.created.room, f.run.seat);
    let whole = content(room, seat, ask);
    let personal = f.node.personal_room();
    let runs = BTreeSet::from([seat]);
    let mut bad = vec![content(personal, seat, ask), json!("no object")];
    for field in ["room", "personal_room_seat", "join_ask"] {
        let mut without = whole.clone();
        without.as_object_mut().unwrap().remove(field);
        let mut damaged = whole.clone();
        damaged[field] = json!("x");
        bad.extend([without, damaged]);
    }
    let count = bad.len();
    for content in bad {
        let cert = Fixture::certificate(f.node.device(), room, SeatKind::Run);
        f.forge(&cert, content);
    }
    let cert = Fixture::certificate(f.node.device(), room, SeatKind::Run);
    f.forge(&cert, whole);

    let (found, left_out) = readable_joined_seats(&f.store, f.node.this(), &runs).unwrap();
    assert_eq!(found.len(), 1, "the whole join does");
    assert_eq!(left_out.len(), count, "each is told (I6)");
    for join in &left_out {
        assert!(matches!(join, LeftOut::Malformed { join, .. } if join.seq == Seq::FIRST));
        assert_eq!(join.room(), Some(room), "its pins are named");
        assert!(join.to_string().starts_with(MALFORMED), "{join}");
    }
    let every = joined_seats(&f.store, f.node.this(), &runs);
    assert!(
        matches!(every, Err(AdminError::Node(why)) if why == MALFORMED),
        "{every:?}"
    );
}

/// I3, I6: a join that cannot be read back is named, as its run would
/// lose the room's pins without a word, and hides no other join.
#[test]
fn a_join_that_cannot_be_read_back_is_named_and_hides_no_other() {
    let mut f = fixture();
    let this = f.node.this();
    let other = f
        .node
        .create_room(&f.home, &mut f.store, "other", &mut OsEntropy)
        .unwrap();
    let damaged = f.join(f.created.clone());
    let kept = f.join(other);
    f.damage_join(damaged.writer);

    let (found, left_out) = readable_joined_seats(&f.store, this, &[f.run.seat].into()).unwrap();
    let whole = joined_seats(&f.store, this, &[f.run.seat].into());

    assert_eq!(found, [kept]);
    let at = Address::new(damaged.writer, Seq::FIRST);
    let named =
        |e: &StoreError| matches!(e, StoreError::Corrupt { address: Some(a), .. } if *a == at);
    let [LeftOut::Unreadable { room, why: unread }] = &left_out[..] else {
        panic!("{left_out:?}");
    };
    assert!(named(unread), "{unread}");
    assert_eq!(*room, damaged.room);
    assert_eq!(left_out[0].room(), Some(damaged.room), "its pins are named");
    let said = left_out[0].to_string();
    assert!(said.starts_with("a join cannot be read back: "), "{said}");
    let Err(AdminError::Store(why)) = whole else {
        panic!("the join was read: {whole:?}");
    };
    assert!(named(&why), "{why}");
    let seat_in = |room| {
        let (found, left_out) = joined_seat(&f.store, this, room, f.run.seat).unwrap();
        assert_eq!(left_out.len(), 1, "one join may be this run's");
        found
    };
    assert_eq!(seat_in(kept.room), Some(kept));
    assert_eq!(seat_in(damaged.room), None, "it may be asked for again");
}

/// I6, I8: a join of a seat this node's device key did not certify adds no
/// seat to this node's runs whatever it says, so one that does not say it
/// or cannot be read back is counted, names no room and fails no lookup.
#[test]
fn an_uncertified_seats_join_that_does_not_read_is_told_and_names_no_room() {
    let mut f = fixture();
    let kept = f.join(f.created.clone());
    let peer = DeviceKey::mint(&mut OsEntropy).unwrap();
    let mut forged = Vec::new();
    for _ in 0..2 {
        let cert = Fixture::certificate(&peer, f.created.room, SeatKind::Run);
        f.forge(&cert, json!("x"));
        forged.push(Address::new(cert.writer_id(), Seq::FIRST));
    }
    f.damage_join(forged[0].writer);
    let runs = [f.run.seat].into();

    let (found, left_out) = readable_joined_seats(&f.store, f.node.this(), &runs).unwrap();

    assert_eq!(found, [kept]);
    let told: BTreeSet<Address> = left_out
        .iter()
        .map(|join| match join {
            LeftOut::NoRunSeat(NoRunSeat::Uncertified(at)) => *at,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(told, BTreeSet::from_iter(forged.clone()));
    let (_, none) = joined_seats(&f.store, f.node.this(), &runs).unwrap();
    let forged = forged.into_iter().map(NoRunSeat::Uncertified);
    assert_eq!(BTreeSet::from_iter(none), forged.collect());
    assert!(left_out.iter().all(|join| join.room().is_none()));
    assert_eq!(f.joined(), [kept]);
}

#[test]
fn a_join_of_a_seat_this_nodes_device_key_did_not_certify_as_a_run_seat_adds_no_room() {
    let mut f = fixture();
    let ask = f.ask().address;
    let (room, seat) = (f.created.room, f.run.seat);
    let stranger = DeviceKey::mint(&mut OsEntropy).unwrap();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let mut changed = Fixture::certificate(f.node.device(), room, SeatKind::Run);
    changed.ingest_seat = true;
    let bad = [
        Fixture::certificate(&stranger, room, SeatKind::Run),
        Fixture::certificate(f.node.device(), room, SeatKind::Device),
        SeatCertificate::issue(f.node.device(), &key, room, SeatKind::Run, true).unwrap(),
        changed,
    ];
    let count = bad.len();
    for cert in bad {
        f.forge(&cert, content(room, seat, ask));
    }

    assert_eq!(f.joined(), []);
    let runs = [seat].into();
    let (_, left_out) = readable_joined_seats(&f.store, f.node.this(), &runs).unwrap();
    assert_eq!(left_out.len(), count, "each is told (I6)");
    for join in &left_out {
        assert!(
            matches!(join, LeftOut::NoRunSeat(NoRunSeat::Uncertified(at)) if at.seq == Seq::FIRST)
        );
        assert!(join.to_string().contains("did not certify"), "{join}");
        assert_eq!(join.room(), None, "it adds no room (I8)");
    }
}

/// I8: a join another node's seat claims for this node's run makes none of
/// that seat's events the run's, for a quarantine or a purge by run, nor
/// closes a residual risk.
#[test]
fn a_seat_another_nodes_device_key_certified_is_no_seat_of_this_nodes_run() {
    let mut f = fixture();
    let own = a_line_of_the_joined_seat(&mut f).writer;
    let (room, seat, ask) = (f.created.room, f.run.seat, f.ask().address);
    let peer = DeviceKey::mint(&mut OsEntropy).unwrap();
    let cert = Fixture::certificate(&peer, room, SeatKind::Run);

    f.forge(&cert, content(room, seat, ask));

    let names: Vec<WriterId> = run_names(&f.store).unwrap().into_keys().collect();
    assert_eq!(BTreeSet::from_iter(names), [f.run.writer, own].into());
    let open = crate::act::open_residual_risks(&f.store).unwrap();
    assert!(open.runs.contains(&cert.writer_id()), "{open:?}");
    assert_eq!(open.unreadable_joins, 0);
}

#[test]
fn a_join_whose_stored_seat_is_not_its_certificates_or_has_none_adds_no_room() {
    let mut f = fixture();
    let ask = f.ask().address;
    let (room, seat) = (f.created.room, f.run.seat);
    let cert = Fixture::certificate(f.node.device(), room, SeatKind::Run);
    let honest = seat_record(&cert);
    let other = Fixture::certificate(f.node.device(), room, SeatKind::Run);
    for (n, certificate) in [other.to_value(), json!({})].into_iter().enumerate() {
        let writer = WriterId::derive(&[n as u8; 32]);
        let stored = StoredSeat {
            writer,
            seat: SeatId::derive(&room, &[n as u8; 32]),
            certificate,
            ..honest.clone()
        };
        let join = new_event(
            [1; 32],
            EventKind::Join,
            Provenance::Assistant,
            content(room, seat, ask),
        );
        let appends = [(writer, &[join][..])];
        f.store.add_seat_and_append_each(&stored, &appends).unwrap();
    }

    assert_eq!(f.joined(), []);
}

#[test]
fn an_ask_stands_once_a_purge_erased_it() {
    let mut f = fixture();
    let ask = f.ask();
    let run = f.run.writer;
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let joined = record(&mut f.store, &f.node, &key, run, &ask, &mut OsEntropy).unwrap();
    let selected = select(&f.store, &Scope::Room(ask.room)).unwrap();
    let Selected::Ready(selection) = selected else {
        panic!("refused: {selected:?}");
    };

    carry_out(
        &mut f.store,
        &f.node,
        &selection.plans,
        None,
        &[],
        &mut OsEntropy,
    )
    .unwrap();

    let erased = f.store.event(ask.address).unwrap().unwrap();
    assert_eq!(erased.content, None);
    assert_eq!(f.joined(), [joined]);
    assert!(is_asked(&f.store, f.node.this(), ask.room, ask.personal_room_seat).unwrap());
}

#[test]
fn a_run_in_two_rooms_has_both_seats_once_a_purge_erased_one_ask() {
    let mut f = fixture();
    let other = f
        .node
        .create_room(&f.home, &mut f.store, "other", &mut OsEntropy)
        .unwrap();
    let elsewhere = f.ask_in(other.writer, other.room, f.run.seat);
    let elsewhere = ask_at(&f.store, f.node.this(), elsewhere).unwrap().unwrap();
    let mut joined = Vec::new();
    for ask in [f.ask(), elsewhere] {
        let (key, run) = (SeatKey::mint(&mut OsEntropy).unwrap(), f.run.writer);
        joined.push(record(&mut f.store, &f.node, &key, run, &ask, &mut OsEntropy).unwrap());
    }
    joined.sort_by_key(|j| j.writer);
    let Selected::Ready(got) = select(&f.store, &Scope::Room(other.room)).unwrap() else {
        panic!("the purge of a created room was refused");
    };

    carry_out(&mut f.store, &f.node, &got.plans, None, &[], &mut OsEntropy).unwrap();

    assert_eq!(f.joined(), joined);
}

#[test]
fn the_asks_for_a_run_seat_are_those_in_the_rooms_device_seat_naming_both() {
    let mut f = fixture();
    let (room, seat) = (f.created.room, f.run.seat);
    let asked = |f: &Fixture, room| is_asked(&f.store, f.node.this(), room, seat).unwrap();
    assert!(!asked(&f, room));
    let stranger = SeatId::derive(&room, &[7; 32]);
    f.ask_in(f.created.writer, room, stranger);
    f.ask_in(f.node.device_writer(), room, seat);
    assert!(!asked(&f, room));

    f.ask();

    assert!(asked(&f, room));
    assert!(!asked(&f, RoomId::derive(&[9; 32], &[9; 16])));
    assert!(!asked(&f, f.node.personal_room()));
}

#[test]
fn an_ask_to_join_the_personal_room_is_none_as_every_run_has_a_seat_there() {
    let mut f = fixture();
    let (personal, seat) = (f.node.personal_room(), f.run.seat);

    let address = f.ask_in(f.node.device_writer(), personal, seat);

    assert_eq!(ask_at(&f.store, f.node.this(), address).unwrap(), None);
    assert!(!is_asked(&f.store, f.node.this(), personal, seat).unwrap());
}

#[test]
fn the_personal_room_seats_of_writers_are_their_own_there() {
    let mut f = fixture();
    let ask = f.ask();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let run = f.run.writer;
    let joined = record(&mut f.store, &f.node, &key, run, &ask, &mut OsEntropy).unwrap();
    let nobody = WriterId::derive(&[9; 32]);
    let of = |writers: &[WriterId]| personal_room_seats(&f.store, f.node.this(), writers).unwrap();

    assert_eq!(of(&[run]), [f.run.seat].into());
    assert!(of(&[nobody, joined.writer]).is_empty());
    assert!(of(&[]).is_empty());
}

/// Records the fixture's run as one ingest holds, named `s1`, and gives
/// the address of a web line in the log of the seat it joined a room with.
fn a_line_of_the_joined_seat(f: &mut Fixture) -> Address {
    let run = store::IngestedRun {
        writer: f.run.writer,
        path: "/t/s1.jsonl".to_owned(),
        harness_session: "s1".to_owned(),
        agent_id: None,
    };
    f.store.add_run(&run).unwrap();
    let joined = f.join(f.created.clone());
    let content = json!({"text": "poisoned page"});
    let line = new_event([2; 32], EventKind::TranscriptLine, Provenance::Web, content);

    f.store.append(joined.writer, &[line]).unwrap()[0]
}

/// I5: a run's name covers all the run wrote, in whichever room.
#[test]
fn a_quarantine_and_a_purge_of_a_run_reach_the_seat_it_joined_a_room_with() {
    let mut f = fixture();
    let line = a_line_of_the_joined_seat(&mut f);
    let named = [f.run.writer, line.writer].map(|w| (w, "s1".to_owned()));
    assert_eq!(run_names(&f.store).unwrap(), named.into());
    let holds = |f: &Fixture| {
        let room = f.node.personal_room();
        let quarantine = quarantine::Quarantine::load(&f.store, room).unwrap();
        quarantine.holds(line).unwrap()
    };
    assert!(!holds(&f));

    let act = Act::QuarantineAdd {
        selector: quarantine::Selector::run("s1").unwrap(),
        reason: String::new(),
        class: crate::act::Class::Widening,
        seen: Vec::new(),
    };
    f.append(f.node.device_writer(), &act);

    assert!(holds(&f));
    let Selected::Ready(purge) = select(&f.store, &Scope::run("s1").unwrap()).unwrap() else {
        panic!("the line may be purged");
    };
    assert!(purge.plans.iter().any(|p| p.tombstone.covers(line)));
}

/// I5: a join no one can read may be of the run asked about.
#[test]
fn no_run_is_named_while_a_join_cannot_be_read_back() {
    let mut f = fixture();
    let line = a_line_of_the_joined_seat(&mut f);
    f.damage_join(line.writer);

    let named = run_names(&f.store);

    assert!(matches!(named, Err(AdminError::Store(_))), "{named:?}");
}

/// I5, I6: a joined seat may be of the run asked about while no one can tell
/// from the certificates whose it is.
#[test]
fn no_run_is_named_while_a_certificate_that_tells_whose_a_seat_is_does_not_read() {
    for run_seat in [true, false] {
        let mut f = fixture();
        let line = a_line_of_the_joined_seat(&mut f);
        let writer = if run_seat { f.run.writer } else { line.writer };
        let damage = "UPDATE seats SET certificate = '{}' WHERE writer = ?1";
        let conn = rusqlite::Connection::open(f.home.store()).unwrap();
        assert_eq!(conn.execute(damage, [writer.to_string()]).unwrap(), 1);

        assert!(run_names(&f.store).is_err(), "run seat: {run_seat}");
    }
}

/// LANE-23: an ask MUST say what it covers, and which run and room.
#[test]
fn an_act_that_leaves_out_what_an_ask_says_is_none() {
    let mut f = fixture();
    let at = f.ask().address;
    let act = Act::JoinAsk {
        room: f.created.room,
        personal_room_seat: f.run.seat,
    };
    let whole = event(&act, &mut OsEntropy).unwrap().content;
    assert!(Ask::read(at, &whole).is_some());
    for field in ["covers", "room", "personal_room_seat"] {
        let mut without = whole.clone();
        without.as_object_mut().unwrap().remove(field).unwrap();
        let mut damaged = whole.clone();
        damaged[field] = json!("x");
        for content in [without, damaged] {
            assert!(is_ask(&content));
            assert_eq!(Ask::read(at, &content), None, "{field}");
        }
    }
    let mut other = whole;
    other["act"] = json!("pin_add");
    assert!(!is_ask(&other));
    assert_eq!(Ask::read(at, &other), None);
}

/// A seat whose join does not read, or names a run the node does not hold,
/// may be a run's own, so no join closes a residual risk.
#[test]
fn a_seat_whose_join_names_no_run_held_here_counts_as_a_run() {
    let mut f = fixture();
    let joined = f.join(f.created.clone());
    let runs = |f: &Fixture| crate::act::open_residual_risks(&f.store).unwrap().runs;
    assert_eq!(runs(&f), [f.run.writer]);

    f.damage_join(joined.writer);
    let open = crate::act::open_residual_risks(&f.store).unwrap();
    assert_eq!(open.unreadable_joins, 1, "the join is told (I6)");
    let both = BTreeSet::from([f.run.writer, joined.writer]);
    assert_eq!(BTreeSet::from_iter(runs(&f)), both);

    let room = f.created.room;
    let cert = Fixture::certificate(f.node.device(), room, SeatKind::Run);
    let nobody = SeatId::derive(&room, &[7; 32]);
    f.forge(&cert, content(room, nobody, joined.ask));
    assert_eq!(runs(&f).len(), 3);
    assert!(runs(&f).contains(&cert.writer_id()));
}
