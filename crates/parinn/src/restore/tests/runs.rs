//! A node whose runs, rooms and joins a test records itself, without a
//! harness: for the tests of what a restore block holds of each room.

use administration::act::{Act, Class, record_in};
use administration::home::Home;
use administration::join;
use administration::node::Node;
use administration::quarantine::Selector;
use configuration::Sources;
use key::random::OsEntropy;
use key::signing::SeatKey;
use record::id::{Address, RoomId};
use store::{IngestedRun, Store, StoredSeat};
use testkit::TempDir;

use std::path::PathBuf;

/// The harness session most tests are about.
pub(crate) const SESSION: &str = "s1";

pub(crate) struct Runs {
    dir: TempDir,
    pub(crate) home: Home,
    pub(crate) store: Store,
    pub(crate) node: Node,
}

impl Runs {
    /// A node with no run, and no room but the personal one.
    pub(crate) fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
        home.create().unwrap();
        let mut store = Store::open(&home.store()).unwrap();
        let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();

        Self {
            dir,
            home,
            store,
            node,
        }
    }

    /// Settings layers of this node, where no file is yet.
    pub(crate) fn sources(&self) -> Sources {
        super::sources(self.dir.path())
    }

    /// Records a run of the harness session `name`, of its subagent
    /// `agent` when given, and gives its run seat in the personal room.
    /// A second one of the same run is that of a restarted MCP server.
    pub(crate) fn run(&mut self, name: &str, agent: Option<&str>) -> StoredSeat {
        let key = SeatKey::mint(&mut OsEntropy).unwrap();
        let seat = self
            .node
            .certify_run_seat(&mut self.store, &key, &mut OsEntropy)
            .unwrap();
        self.store
            .add_run(&IngestedRun {
                writer: seat.writer,
                path: self.transcript(name, agent).display().to_string(),
                harness_session: name.to_owned(),
                agent_id: agent.map(str::to_owned),
            })
            .unwrap();

        seat
    }

    /// Where the harness writes the transcript of the main run of the
    /// harness session `name`, or of its subagent `agent`. No file is
    /// there until a test writes it.
    pub(crate) fn transcript(&self, name: &str, agent: Option<&str>) -> PathBuf {
        let dir = self.dir.path().join("t");

        match agent {
            Some(id) => dir.join(format!("{name}/subagents/agent-{id}.jsonl")),
            None => dir.join(format!("{name}.jsonl")),
        }
    }

    /// Creates a room, and gives this node's device seat in it.
    pub(crate) fn room(&mut self) -> StoredSeat {
        self.node
            .create_room(&self.home, &mut self.store, "release", &mut OsEntropy)
            .unwrap()
    }

    /// Adds a constraint pin of `text` to the room of the device seat
    /// `device`, and gives its id.
    pub(crate) fn pin(&mut self, device: &StoredSeat, text: &str) -> Address {
        let act = Act::PinAdd {
            room: device.room.to_string(),
            pin_type: "constraint".to_owned(),
            priority: 1,
            text: text.to_owned(),
        };

        self.record(device, &act)
    }

    /// Adds a version of `text` to the pin at `pin`, of the room of the
    /// device seat `device`, and gives that version's address.
    pub(crate) fn edit(&mut self, device: &StoredSeat, pin: Address, text: &str) -> Address {
        let text = text.to_owned();

        self.record(device, &Act::PinEdit { pin, text })
    }

    /// Quarantines the event at `address` as a widening act, in this
    /// node's personal room.
    pub(crate) fn quarantine(&mut self, address: Address) {
        let act = Act::QuarantineAdd {
            selector: Selector::Range {
                writer: address.writer,
                first: address.seq,
                last: address.seq,
            },
            reason: String::new(),
            class: Class::Widening,
            seen: Vec::new(),
        };
        let writer = self.node.device_writer();

        record_in(
            &mut self.store,
            &self.node,
            writer,
            &act,
            &[],
            &mut OsEntropy,
        )
        .unwrap();
    }

    /// Damages the content of each join recorded so far.
    pub(crate) fn damage_joins(&self) {
        let conn = rusqlite::Connection::open(self.home.store()).unwrap();
        let damage = "UPDATE events SET content = '{' WHERE kind = 'join'";
        assert!(conn.execute(damage, []).unwrap() > 0);
    }

    /// Has no joined seat a certificate of this node's device key.
    pub(crate) fn uncertify_joined_seats(&self) {
        let conn = rusqlite::Connection::open(self.home.store()).unwrap();
        let change = "UPDATE seats SET certificate = '{}' \
             WHERE writer IN (SELECT writer FROM events WHERE kind = 'join')";
        assert!(conn.execute(change, []).unwrap() > 0);
    }

    /// Has each ask recorded so far name another run seat, so that no join
    /// is on one.
    pub(crate) fn change_asks(&self) {
        self.change_acts("join_ask", "personal_room_seat");
    }

    /// Damages the selector of each quarantine recorded so far.
    pub(crate) fn damage_quarantines(&self) {
        self.change_acts("quarantine_add", "selector");
    }

    /// Sets `field` of each principal act named `act` to what does not
    /// read.
    fn change_acts(&self, act: &str, field: &str) {
        let conn = rusqlite::Connection::open(self.home.store()).unwrap();
        let change = "UPDATE events SET content = json_set(content, ?1, 'x') \
                      WHERE json_valid(content) AND json_extract(content, '$.act') = ?2";
        let changed = conn.execute(change, [&format!("$.{field}"), act]);
        assert!(changed.unwrap() > 0);
    }

    /// Records `act` in the device seat `device`.
    fn record(&mut self, device: &StoredSeat, act: &Act) -> Address {
        let (store, node) = (&mut self.store, &self.node);

        record_in(store, node, device.writer, act, &[], &mut OsEntropy).unwrap()
    }

    /// Has the run whose run seat in the personal room is `run` join the
    /// room of the device seat `device`, its principal having asked for
    /// it, and gives the room.
    pub(crate) fn join(&mut self, run: &StoredSeat, device: &StoredSeat) -> RoomId {
        let act = Act::JoinAsk {
            room: device.room,
            personal_room_seat: run.seat,
        };
        let address = self.record(device, &act);
        let ask = join::ask_at(&self.store, self.node.this(), address)
            .unwrap()
            .unwrap();
        let key = SeatKey::mint(&mut OsEntropy).unwrap();
        let (store, node) = (&mut self.store, &self.node);

        join::record(store, node, &key, run.writer, &ask, &mut OsEntropy)
            .unwrap()
            .room
    }

    /// Has the subagent whose run seat in the personal room is `subagent`
    /// join the room of the device seat `device` under the seat the run of
    /// `main`, its harness session's main run, joined it with, as the MCP
    /// server that holds both keys does, and gives the room.
    pub(crate) fn join_under(
        &mut self,
        main: &StoredSeat,
        subagent: &StoredSeat,
        device: &StoredSeat,
    ) -> RoomId {
        let (store, node) = (&mut self.store, &self.node);
        let main = join::joined_seat(store, node.this(), device.room, main.seat)
            .unwrap()
            .0
            .unwrap();
        let key = SeatKey::mint(&mut OsEntropy).unwrap();

        join::record_under(
            store,
            node,
            &key,
            main.room,
            main.seat,
            subagent.seat,
            &mut OsEntropy,
        )
        .unwrap()
        .room
    }
}
