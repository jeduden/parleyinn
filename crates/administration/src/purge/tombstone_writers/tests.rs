use super::*;
use crate::home::Home;
use crate::node::Node;
use crate::node_identity::IdentitySource;
use key::certificate::SeatKind;
use key::key_event::KeyEvent;
use key::random::OsEntropy;
use key::recovery_key::RecoveryKey;
use key::signing::{DeviceKey, SeatKey};
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use record::id::RoomId;
use store::NewEvent;
use testkit::TempDir;

struct Fixture {
    dir: TempDir,
    home: Home,
    store: Store,
    node: Node,
}

fn fixture() -> Fixture {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("machine-id"), "first").unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![dir.path().join("machine-id")]));
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();

    Fixture {
        dir,
        home,
        store,
        node,
    }
}

impl Fixture {
    fn load(&self) -> TombstoneWriters {
        TombstoneWriters::load(&self.store, &self.node.device().public()).unwrap()
    }

    /// Appends the inception of `key` to the log of `device`.
    fn begin(&mut self, key: &DeviceKey, device: &StoredSeat) {
        let recovery = RecoveryKey::mint(&mut OsEntropy).unwrap();
        let minted = NewEvent {
            kind: EventKind::KeyEvent,
            provenance: Provenance::Structural,
            content: KeyEvent::minted(key, recovery.public()).unwrap().to_value(),
            commitment_key: CommitmentKey::from_bytes([1; 32]),
            transcript_timestamp: None,
        };
        self.store.append(device.writer, &[minted]).unwrap();
    }
}

/// A seat of `kind` that `key` certified in `room`, with no events.
fn seated(store: &mut Store, key: &DeviceKey, room: RoomId, kind: SeatKind) -> StoredSeat {
    let seat = SeatKey::mint(&mut OsEntropy).unwrap();
    let cert = SeatCertificate::issue(key, &seat, room, kind, false).unwrap();
    let seat = StoredSeat {
        writer: cert.writer_id(),
        seat: cert.seat_id(),
        room,
        certificate: cert.to_value(),
    };
    store.add_seat(&seat).unwrap();

    seat
}

fn room(n: u8) -> RoomId {
    RoomId::derive(&[n; 32], &[n; 16])
}

#[test]
fn this_node_s_writers_ask_the_personal_room_and_another_node_s_every_device_seat() {
    let mut f = fixture();
    let [other, third] = [(); 2].map(|()| DeviceKey::mint(&mut OsEntropy).unwrap());
    let its_device = seated(&mut f.store, &other, room(2), SeatKind::Device);
    f.begin(&other, &its_device);
    let its_run = seated(&mut f.store, &other, room(2), SeatKind::Run);
    // A device seat counts for what its certificate says it is, its
    // key's inception held or not.
    let elsewhere = seated(&mut f.store, &third, room(3), SeatKind::Device);
    let own_there = seated(&mut f.store, f.node.device(), room(2), SeatKind::Run);
    let own_device = f.store.seat(f.node.device_writer()).unwrap().unwrap();

    let writers = f.load();

    let personal = [own_device.writer];
    assert_eq!(writers.of(&own_device), personal);
    assert_eq!(writers.of(&own_there), personal, "in a room they share");
    let every: BTreeSet<WriterId> = writers.of(&its_run).iter().copied().collect();
    assert_eq!(
        every,
        BTreeSet::from([own_device.writer, its_device.writer, elsewhere.writer])
    );
    assert_eq!(writers.of(&its_device), writers.of(&its_run));
}

#[test]
fn a_writer_no_device_seat_shows_to_be_another_node_s_is_read_as_this_node_s() {
    let mut f = fixture();
    let unknown = DeviceKey::mint(&mut OsEntropy).unwrap();
    seated(&mut f.store, &unknown, room(2), SeatKind::Device);
    let run = seated(&mut f.store, &unknown, room(2), SeatKind::Run);
    let unread = StoredSeat {
        certificate: serde_json::Value::Null,
        ..run.clone()
    };

    let writers = f.load();

    for seat in [run, unread] {
        assert_eq!(writers.of(&seat), [f.node.device_writer()]);
    }
}

#[test]
fn after_a_node_identity_change_the_genesis_seat_is_asked_first_and_then_the_new_key_s() {
    let mut f = fixture();
    let first = f.node.device_writer();
    let before = f.store.seat(first).unwrap().unwrap();
    std::fs::write(f.dir.path().join("machine-id"), "second").unwrap();
    f.node = Node::open(&f.home, &mut f.store, &mut OsEntropy).unwrap();
    let after = f.store.seat(f.node.device_writer()).unwrap().unwrap();

    let writers = f.load();

    for seat in [&before, &after] {
        assert_eq!(writers.of(seat), [first, after.writer]);
    }
}

#[test]
fn no_tombstone_explains_a_loss_where_the_node_s_own_device_seat_is_not_found() {
    let f = fixture();
    let own = f.store.seat(f.node.device_writer()).unwrap().unwrap();
    let stranger = DeviceKey::mint(&mut OsEntropy).unwrap();

    let writers = TombstoneWriters::load(&f.store, &stranger.public()).unwrap();

    assert_eq!(writers, TombstoneWriters::default());
    assert!(writers.of(&own).is_empty());
}
