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
        joined_seats(&self.store, self.node.this(), &[self.run.seat].into()).unwrap()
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
        joined_seats(&f.store, f.node.this(), &seats).unwrap()
    };
    assert_eq!(of(&[other]), []);
    assert_eq!(of(&[]), []);
    assert_eq!(of(&[other, f.run.seat]), [joined]);
    let again = Node::find(&f.home, &f.store).unwrap();
    let found = joined_seats(&f.store, again.this(), &[f.run.seat].into()).unwrap();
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
        let found = joined_seat(&f.store, f.node.this(), room, seat).unwrap();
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
    assert_eq!(newest_of(&[newest, run, nobody]), Some(f.run.seat));
    assert_eq!(newest_of(&[ingest.writer, f.created.writer]), None);
    assert_eq!(newest_of(&[]), None);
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
}

#[test]
fn a_join_that_does_not_read_or_names_another_room_adds_none() {
    let mut f = fixture();
    let ask = f.ask().address;
    let (room, seat) = (f.created.room, f.run.seat);
    let whole = content(room, seat, ask);
    let personal = f.node.personal_room();
    let mut bad = vec![content(personal, seat, ask), json!("no object")];
    for field in ["room", "personal_room_seat", "join_ask"] {
        let mut without = whole.clone();
        without.as_object_mut().unwrap().remove(field);
        let mut damaged = whole.clone();
        damaged[field] = json!("x");
        bad.extend([without, damaged]);
    }
    for content in bad {
        let cert = Fixture::certificate(f.node.device(), room, SeatKind::Run);
        f.forge(&cert, content);
    }
    assert_eq!(f.joined(), []);

    let cert = Fixture::certificate(f.node.device(), room, SeatKind::Run);
    f.forge(&cert, whole);
    assert_eq!(f.joined().len(), 1, "the whole join does");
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
    let damage = "UPDATE events SET content = '{' WHERE writer = ?1";
    rusqlite::Connection::open(f.home.store())
        .unwrap()
        .execute(damage, [damaged.writer.to_string()])
        .unwrap();

    let (found, unread) = readable_joined_seats(&f.store, this, &[f.run.seat].into()).unwrap();
    let whole = joined_seats(&f.store, this, &[f.run.seat].into());

    assert_eq!(found, [kept]);
    let at = Address::new(damaged.writer, Seq::FIRST);
    let named =
        |e: &StoreError| matches!(e, StoreError::Corrupt { address: Some(a), .. } if *a == at);
    assert!(unread.len() == 1 && named(&unread[0]), "{unread:?}");
    let Err(AdminError::Store(why)) = whole else {
        panic!("the join was read: {whole:?}");
    };
    assert!(named(&why), "{why}");
    let seat_in = |room| joined_seat(&f.store, this, room, f.run.seat).unwrap();
    assert_eq!(seat_in(kept.room), Some(kept));
    assert_eq!(seat_in(damaged.room), None, "it may be asked for again");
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
    for cert in bad {
        f.forge(&cert, content(room, seat, ask));
    }

    assert_eq!(f.joined(), []);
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

    carry_out(&mut f.store, &f.node, &got.plans, None, &mut OsEntropy).unwrap();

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
