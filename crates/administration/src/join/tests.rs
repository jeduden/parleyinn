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

    /// The run seat in the personal room of a new subagent.
    fn subagent(&mut self) -> StoredSeat {
        let key = SeatKey::mint(&mut OsEntropy).unwrap();
        let (store, node) = (&mut self.store, &self.node);

        node.certify_run_seat(store, &key, &mut OsEntropy).unwrap()
    }

    /// The join, recorded, of the subagent whose run seat in the personal
    /// room is `subagent` under `main`.
    fn join_under(&mut self, main: &JoinedSeat, subagent: SeatId) -> JoinedSeat {
        let key = SeatKey::mint(&mut OsEntropy).unwrap();
        let (store, node) = (&mut self.store, &self.node);

        record_under(store, node, &key, main, subagent, &mut OsEntropy).unwrap()
    }

    /// The seats the run joined with.
    fn joined(&self) -> Vec<JoinedSeat> {
        self.joined_by(self.run.seat)
    }

    /// The seats the run whose run seat in the personal room is `seat`
    /// joined with.
    fn joined_by(&self, seat: SeatId) -> Vec<JoinedSeat> {
        joined_seats(&self.store, self.node.this(), &[seat].into()).unwrap()
    }

    /// Damages the content of every event of `writer` in the store.
    fn damage(&self, writer: WriterId) {
        let damage = "UPDATE events SET content = '{' WHERE writer = ?1";
        rusqlite::Connection::open(self.home.store())
            .unwrap()
            .execute(damage, [writer.to_string()])
            .unwrap();
    }

    /// The kind, provenance and content of each event of `writer`.
    fn events(&self, writer: WriterId) -> Vec<(EventKind, Provenance, Value)> {
        let log = self.store.log(writer).unwrap().into_iter();
        let read = |s: store::Stored| {
            let header = s.link.header;
            (header.kind, header.provenance, s.content.unwrap())
        };

        log.map(read).collect()
    }

    /// Checks that `joined` is a run seat this node certified, its
    /// certificate record the newest event of this node's device seat, and
    /// that every segment is closed and the record verifies.
    #[track_caller]
    fn check_certified(&self, joined: &JoinedSeat) {
        let seat = self.store.seat(joined.writer).unwrap().unwrap();
        let cert = SeatCertificate::from_value(&seat.certificate).unwrap();
        assert_eq!(
            (cert.seat_kind, cert.ingest_seat, cert.certifying_key),
            (SeatKind::Run, false, self.node.device().public())
        );
        let content = json!({
            "certificate": cert.digest().to_hex(),
            "seat": joined.seat.to_string(),
            "writer": joined.writer.to_string(),
        });
        let certificate = (
            EventKind::CertificateRecord,
            Provenance::Structural,
            content,
        );
        let device = self.events(self.node.device_writer());
        assert_eq!(device.last(), Some(&certificate));
        let open = self.store.open_segments().unwrap();
        assert!(open.is_empty(), "each segment closes (REC-19): {open:?}");
        crate::verify::verify(&self.store, &self.node.device().public()).unwrap();
    }

    /// Records a seat under `cert` whose writer begins with a join of
    /// `content`, and gives that seat.
    fn forge(&mut self, cert: &SeatCertificate, content: Value) -> SeatId {
        let seat = seat_record(cert);
        let join = new_event([1; 32], EventKind::Join, Provenance::Assistant, content);
        let appends = [(seat.writer, &[join][..])];
        self.store
            .add_seat_and_append_each(&seat, &appends)
            .unwrap();

        seat.seat
    }

    /// A seat certificate of `device` for a new seat of `kind` in `room`.
    fn certificate(device: &DeviceKey, room: RoomId, kind: SeatKind) -> SeatCertificate {
        let key = SeatKey::mint(&mut OsEntropy).unwrap();

        SeatCertificate::issue(device, &key, room, kind, false).unwrap()
    }
}

struct Dry;

impl Entropy for Dry {
    fn fill(&mut self, _buf: &mut [u8]) -> Result<(), KeyError> {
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
            on: JoinedOn::Ask(ask.address),
        }
    );
    let at = ask.address.to_string();
    assert_eq!(
        f.events(f.run.writer),
        [(
            EventKind::JoinRequest,
            Provenance::Assistant,
            json!({"room": room.to_string(), "join_ask": at}),
        )]
    );
    assert_eq!(
        f.events(joined.writer),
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
    f.check_certified(&joined);
}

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
        &main,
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
        assert_eq!(joined_seats(&f.store, this, &runs).unwrap(), every);
    }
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
    assert_eq!(newest_of(&[run, newest, ingest.writer]), Some(newer));
    assert_eq!(newest_of(&[newest, run, nobody]), Some(f.run.clone()));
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

    let main = f.join(f.created.clone());
    let subagent = f.subagent().seat;
    let before = f.store.seats().unwrap();

    let failed = record_under(&mut f.store, &f.node, &key, &main, subagent, &mut Dry);

    assert!(matches!(failed, Err(AdminError::Key(_))), "{failed:?}");
    assert_eq!(f.store.seats().unwrap(), before);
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

/// What a subagent's join says: its content when it names `room`, the
/// run seat `seat` and the main run's seat `main`.
fn content_under(room: RoomId, seat: SeatId, main: SeatId) -> Value {
    json!({
        "room": room.to_string(),
        "personal_room_seat": seat.to_string(),
        "main_run_seat": main.to_string(),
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
    for (named, seat) in bad {
        f.forge(&own(&f), content_under(room, subagent, seat));

        assert_eq!(f.joined_by(subagent), [], "{named}");
    }

    let whole = f.forge(&own(&f), content_under(room, subagent, main.seat));
    let joined = f.joined_by(subagent);
    let joined: Vec<SeatId> = joined.iter().map(|j| j.seat).collect();
    assert_eq!(joined, [whole], "one naming such a seat does");
}

#[test]
fn a_join_that_does_not_read_or_names_another_room_adds_none() {
    let mut f = fixture();
    let main = f.join(f.created.clone()).seat;
    let (room, seat) = (f.created.room, f.subagent().seat);
    // An ask for a subagent's run seat is forged, as no command records one:
    // each join alone then adds a seat, so one naming both is refused for that.
    let ask = f.ask_in(f.created.writer, room, seat);
    let personal = f.node.personal_room();
    let wholes = [content(room, seat, ask), content_under(room, seat, main)];
    let mut both = wholes[0].clone();
    both["main_run_seat"] = wholes[1]["main_run_seat"].clone();
    let mut bad = vec![
        content(personal, seat, ask),
        content_under(personal, seat, main),
        both,
        json!("no object"),
    ];
    for whole in &wholes {
        for field in whole.as_object().unwrap().keys() {
            let mut without = whole.clone();
            without.as_object_mut().unwrap().remove(field);
            let mut damaged = whole.clone();
            damaged[field] = json!("x");
            bad.extend([without, damaged]);
        }
    }
    for content in bad {
        let cert = Fixture::certificate(f.node.device(), room, SeatKind::Run);
        f.forge(&cert, content);
    }
    assert_eq!(f.joined_by(seat), []);

    for whole in wholes {
        let cert = Fixture::certificate(f.node.device(), room, SeatKind::Run);
        f.forge(&cert, whole);
    }
    assert_eq!(f.joined_by(seat).len(), 2, "each whole join does");
}

/// Whether `why` names the join of `writer` as what cannot be read back.
fn names_the_join_of(writer: WriterId, why: &StoreError) -> bool {
    let join = Address::new(writer, Seq::FIRST);

    matches!(why, StoreError::Corrupt { address: Some(at), .. } if *at == join)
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
    f.damage(damaged.writer);

    let (found, unread) = readable_joined_seats(&f.store, this, &[f.run.seat].into()).unwrap();
    let whole = joined_seats(&f.store, this, &[f.run.seat].into());

    assert_eq!(found, [kept]);
    let named = |why: &StoreError| names_the_join_of(damaged.writer, why);
    assert!(unread.len() == 1 && named(&unread[0]), "{unread:?}");
    let Err(AdminError::Store(why)) = whole else {
        panic!("the join was read: {whole:?}");
    };
    assert!(named(&why), "{why}");
    let seat_in = |room| joined_seat(&f.store, this, room, f.run.seat).unwrap();
    assert_eq!(seat_in(kept.room), Some(kept));
    assert_eq!(seat_in(damaged.room), None, "it may be asked for again");
}

/// I6: the main run's join is named, so a caller counts why the seat of
/// its subagent is not found.
#[test]
fn a_subagents_seat_is_not_found_while_its_main_runs_join_cannot_be_read_back() {
    let mut f = fixture();
    let main = f.join(f.created.clone());
    let subagent = f.subagent().seat;
    let joined = f.join_under(&main, subagent);
    assert_eq!(f.joined_by(subagent), [joined]);
    f.damage(main.writer);

    let of_subagent = readable_joined_seats(&f.store, f.node.this(), &[subagent].into());

    let (found, unread) = of_subagent.unwrap();
    assert_eq!(found, []);
    let named = |why| names_the_join_of(main.writer, why);
    assert!(unread.len() == 1 && named(&unread[0]), "{unread:?}");
}

#[test]
fn a_join_of_a_seat_this_nodes_device_key_did_not_certify_as_a_run_seat_adds_no_room() {
    let mut f = fixture();
    let ask = f.ask().address;
    let main = f.join(f.created.clone());
    let (room, subagent) = (f.created.room, f.subagent().seat);
    let stranger = DeviceKey::mint(&mut OsEntropy).unwrap();
    let joins = [
        content(room, f.run.seat, ask),
        content_under(room, subagent, main.seat),
    ];
    for join in joins {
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
            f.forge(&cert, join.clone());
        }
    }

    assert_eq!(f.joined(), [main]);
    assert_eq!(f.joined_by(subagent), []);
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
    let subagent = f.subagent().seat;
    let under = f.join_under(&joined, subagent);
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
    assert_eq!(f.joined_by(subagent), [under]);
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
