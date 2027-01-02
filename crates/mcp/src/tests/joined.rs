//! A node with one run and a room its principal created, which the run
//! joins when a test asks it to: for the tests of what a join changes.

use super::*;
use administration::act::{Act, record_in};
use administration::join::{Ask, JoinedSeat, ask_at, record, record_under};
use administration::node::ThisNode;
use key::signing::SeatKey;
use record::id::{Address, SeatId};
use store::{IngestedRun, StoredSeat};

/// The name of the run.
pub(crate) const RUN: &str = "s1";

pub(crate) struct Joining {
    _dir: TempDir,
    home: Home,
    pub(crate) store: Store,
    node: Node,
    /// The run's run seat in the personal room.
    pub(crate) run: StoredSeat,
    /// This node's device seat in the created room.
    pub(crate) created: StoredSeat,
}

impl Joining {
    /// The run and the room, the run's join not asked for.
    pub(crate) fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
        home.create().unwrap();
        let mut store = Store::open(&home.store()).unwrap();
        let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
        let created = node
            .create_room(&home, &mut store, "release", &mut OsEntropy)
            .unwrap();
        let run = add_run(&node, &mut store, RUN, None);

        Self {
            _dir: dir,
            home,
            store,
            node,
            run,
            created,
        }
    }

    /// Records a run named `name`, and its run seat in the personal room.
    pub(crate) fn add_run(&mut self, name: &str) -> StoredSeat {
        add_run(&self.node, &mut self.store, name, None)
    }

    /// Records the run of the subagent `agent` in the harness session
    /// `name`, and its run seat in the personal room.
    pub(crate) fn add_subagent(&mut self, name: &str, agent: &str) -> StoredSeat {
        add_run(&self.node, &mut self.store, name, Some(agent))
    }

    /// The same node and runs, under another connection to the store.
    pub(crate) fn reopened(&self) -> Reopened {
        let store = Store::open(&self.home.store()).unwrap();
        let node = Node::find(&self.home, &store).unwrap();

        Reopened { store, node }
    }

    pub(crate) fn node(&self) -> ThisNode {
        self.node.this()
    }

    pub(crate) fn room(&self) -> RoomId {
        self.created.room
    }

    /// Records the principal act `act` in `writer`, one of this node's
    /// device seats'.
    pub(crate) fn act(&mut self, writer: WriterId, act: &Act) -> Address {
        record_in(
            &mut self.store,
            &self.node,
            writer,
            act,
            &[],
            &mut OsEntropy,
        )
        .unwrap()
    }

    /// The writer of this node's device seat in the personal room.
    pub(crate) fn device_writer(&self) -> WriterId {
        self.node.device_writer()
    }

    /// Records the principal's ask for the run seat `seat` to join the
    /// created room.
    pub(crate) fn ask(&mut self, seat: SeatId) -> Ask {
        let act = Act::JoinAsk {
            room: self.created.room,
            personal_room_seat: seat,
        };
        let writer = self.created.writer;
        let address = record_in(
            &mut self.store,
            &self.node,
            writer,
            &act,
            &[],
            &mut OsEntropy,
        )
        .unwrap();

        ask_at(&self.store, self.node.this(), address)
            .unwrap()
            .unwrap()
    }

    /// Records the join `ask` asks for, for the run whose run seat in the
    /// personal room is `run`, as the server that holds its key does.
    pub(crate) fn join(&mut self, run: &StoredSeat, ask: &Ask) -> JoinedSeat {
        self.reopened().join(run, ask)
    }

    /// Records the join of the subagent whose run seat in the personal room
    /// is `subagent` under `main`, its main run's seat in the created room.
    pub(crate) fn join_under(&mut self, subagent: &StoredSeat, main: &JoinedSeat) -> JoinedSeat {
        self.reopened().join_under(subagent, main)
    }

    /// The run's ask and join, both recorded.
    pub(crate) fn joined(&mut self) -> JoinedSeat {
        let run = self.run.clone();
        let ask = self.ask(run.seat);

        self.join(&run, &ask)
    }

    /// A server of this node under its own connection to the store, every
    /// call to it one of the run `run`.
    pub(crate) fn server(&self, run: &str) -> Server {
        let store = Store::open(&self.home.store()).unwrap();
        let this = self.node.this();

        Server::new(store, "v9", this.device_key, this.personal_room)
            .with_runs(Box::new(recall_calls::Fixed(run.to_owned())))
            .with_landmarks(Box::new(NoSpan))
    }

    /// Runs `statement` on the store.
    pub(crate) fn sql(&self, statement: &str) {
        let store = rusqlite::Connection::open(self.home.store()).unwrap();
        store.execute(statement, []).unwrap();
    }
}

/// A [`Joining`]'s node under a connection to the store of its own, as
/// the live ingest that records a join has.
pub(crate) struct Reopened {
    store: Store,
    node: Node,
}

impl Reopened {
    /// Records the join `ask` asks for, for the run whose run seat in the
    /// personal room is `run`, as the server that holds its key does.
    pub(crate) fn join(&mut self, run: &StoredSeat, ask: &Ask) -> JoinedSeat {
        let key = SeatKey::mint(&mut OsEntropy).unwrap();
        let (store, node) = (&mut self.store, &self.node);

        record(store, node, &key, run.writer, ask, &mut OsEntropy).unwrap()
    }

    /// Records the join of the subagent whose run seat in the personal room
    /// is `subagent` under `main`, as the server that holds its key does.
    pub(crate) fn join_under(&mut self, subagent: &StoredSeat, main: &JoinedSeat) -> JoinedSeat {
        let key = SeatKey::mint(&mut OsEntropy).unwrap();
        let (store, node) = (&mut self.store, &self.node);

        record_under(
            store,
            node,
            &key,
            main.room,
            main.seat,
            subagent.seat,
            &mut OsEntropy,
        )
        .unwrap()
    }
}

fn add_run(node: &Node, store: &mut Store, name: &str, agent: Option<&str>) -> StoredSeat {
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let seat = node.certify_run_seat(store, &key, &mut OsEntropy).unwrap();
    store
        .add_run(&IngestedRun {
            writer: seat.writer,
            path: format!("/t/{name}{}.jsonl", agent.unwrap_or_default()),
            harness_session: name.to_owned(),
            agent_id: agent.map(str::to_owned),
        })
        .unwrap();

    seat
}
