//! The joins of the runs one MCP server serves, a main run's on its ask and
//! a subagent's under it (LANE-23).

use administration::act::{Act, record_in};
use administration::join::{JoinedOn, ask_at, joined_seats};

use super::*;

/// A node whose MCP server holds the key of the run seat of
/// [`SESSION`]'s main run, and this node's device seat in a room its
/// principal created.
struct Asked {
    dir: TempDir,
    store: Store,
    node: Node,
    seats: RunSeats,
    created: store::StoredSeat,
}

fn asked() -> Asked {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = main_transcript(&dir, &line(1));
    let mut seats = RunSeats::default();
    ingest(&home, &path, &mut seats, None).unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::find(&home, &store).unwrap();
    let created = node
        .create_room(&home, &mut store, "release", &mut OsEntropy)
        .unwrap();

    Asked {
        dir,
        store,
        node,
        seats,
        created,
    }
}

impl Asked {
    /// The writer and the seat of the run seat held.
    fn held(&self) -> (WriterId, SeatId) {
        let [(_, writer)] = &self.seats.runs()[..] else {
            panic!("one run seat is held");
        };

        (*writer, self.store.seat(*writer).unwrap().unwrap().seat)
    }

    /// An ask, recorded, for the run seat `seat` to join the created
    /// room.
    fn ask(&mut self, seat: SeatId) -> Ask {
        let act = Act::JoinAsk {
            room: self.created.room,
            personal_room_seat: seat,
        };
        let writer = self.created.writer;
        let at = record_in(
            &mut self.store,
            &self.node,
            writer,
            &act,
            &[],
            &mut OsEntropy,
        )
        .unwrap();

        ask_at(&self.store, self.node.this(), at).unwrap().unwrap()
    }

    fn join(&mut self, ask: &Ask) -> Result<Option<JoinedSeat>, IngestError> {
        self.seats
            .join(&mut self.store, &self.node, ask, &mut OsEntropy)
    }

    /// The main run's seat in the created room, asked for and joined with.
    fn join_main(&mut self) -> JoinedSeat {
        let main = main_run(SESSION);
        let writer = self.seats.writer(&main).unwrap();
        let ask = self.ask(self.seat_of(writer));

        self.join(&ask).unwrap().unwrap()
    }

    /// Ingests the transcript of the subagent `agent` of `harness_session`,
    /// so its run seat is held, and gives its run.
    fn subagent(&mut self, harness_session: &str, agent: &str) -> RunKey {
        let directory = self.dir.path().join(harness_session).join("subagents");
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!("agent-{agent}.jsonl"));
        std::fs::write(&path, line(1)).unwrap();
        ingest(&home(&self.dir), &path, &mut self.seats, None).unwrap();

        Defaults::of(&path).own()
    }

    /// Joins the subagent's run `run` to the created room under its main
    /// run's join.
    fn join_under(&mut self, run: &RunKey) -> Option<JoinedSeat> {
        let (store, node, room) = (&mut self.store, &self.node, self.created.room);

        self.seats
            .join_under(store, node, run, room, &mut OsEntropy)
            .unwrap()
    }

    fn seat_of(&self, writer: WriterId) -> SeatId {
        self.store.seat(writer).unwrap().unwrap().seat
    }
}

/// The main run of `harness_session`.
fn main_run(harness_session: &str) -> RunKey {
    RunKey {
        agent_id: None,
        harness_session: harness_session.to_owned(),
    }
}

#[test]
fn a_run_joins_with_a_new_seat_key_when_its_run_seat_is_held_here() {
    let mut a = asked();
    let (run, seat) = a.held();
    assert!(a.seats.holds(a.node.personal_room(), seat));
    let ask = a.ask(seat);

    let joined = a.join(&ask).unwrap().unwrap();

    assert_eq!(
        (joined.room, joined.personal_room_seat),
        (a.created.room, seat)
    );
    assert_ne!(joined.writer, run, "a seat key of its own (LANE-23)");
    let (found, _) = joined_seats(&a.store, a.node.this(), &[seat].into()).unwrap();
    assert_eq!(found, [joined]);
    assert_eq!(a.seats.runs().len(), 1, "it still holds one run");
    let rows = a.store.ingested_runs().unwrap();
    assert_eq!(rows.len(), 1, "the join adds no row to the runs ingested");
}

#[test]
fn a_run_joins_a_room_once_however_often_it_is_asked() {
    let mut a = asked();
    let (_, seat) = a.held();
    let (first, second) = (a.ask(seat), a.ask(seat));
    a.join(&first).unwrap().unwrap();

    assert_eq!(a.join(&second).unwrap(), None);
    assert_eq!(a.join(&first).unwrap(), None);
    let (found, _) = joined_seats(&a.store, a.node.this(), &[seat].into()).unwrap();
    assert_eq!(found.len(), 1);
}

#[test]
fn an_ask_naming_a_run_seat_not_held_here_joins_no_run() {
    let mut a = asked();
    let elsewhere = SeatId::derive(&a.node.personal_room(), &[7; 32]);
    assert!(!a.seats.holds(a.node.personal_room(), elsewhere));
    let ask = a.ask(elsewhere);
    let seats = a.store.seats().unwrap();

    assert_eq!(a.join(&ask).unwrap(), None);
    assert_eq!(a.store.seats().unwrap(), seats);
}

/// Random bytes for that many draws, then none.
struct Draws(usize);

impl Entropy for Draws {
    fn fill<'b>(&mut self, buf: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], key::KeyError> {
        let left = self.0.checked_sub(1);
        self.0 = left.ok_or_else(|| key::KeyError::Entropy("no entropy".to_owned()))?;
        OsEntropy.fill(buf)
    }
}

#[test]
fn a_join_that_fails_is_returned_and_can_be_tried_again() {
    let mut a = asked();
    let (_, seat) = a.held();
    let ask = a.ask(seat);

    let failed = a.seats.join(&mut a.store, &a.node, &ask, &mut Draws(0));

    assert!(matches!(failed, Err(IngestError::Key(_))), "{failed:?}");
    assert!(a.join(&ask).unwrap().is_some());
}

#[test]
fn the_run_seats_held_are_counted_one_for_each_run_and_none_for_a_room_joined() {
    let mut a = asked();
    assert_eq!(a.seats.count(), 1);
    a.join_main();
    assert_eq!(a.seats.count(), 1);

    a.subagent(SESSION, "a1");

    assert_eq!(a.seats.count(), 2);
    assert_eq!(a.seats.runs().len(), 2);
}

#[test]
fn the_subagents_to_join_are_those_of_the_main_run_that_joined_until_they_have() {
    let mut a = asked();
    let room = a.created.room;
    let (first, second) = (a.subagent(SESSION, "a1"), a.subagent(SESSION, "a2"));
    a.subagent("another harness session", "a1");
    assert_eq!(a.seats.subagents_to_join(), [], "the main run joined none");

    a.join_main();

    let both = [(first.clone(), room), (second.clone(), room)];
    assert_eq!(a.seats.subagents_to_join(), both);
    a.join_under(&first).unwrap();
    assert_eq!(a.seats.subagents_to_join(), both[1..]);
    a.join_under(&second).unwrap();
    assert_eq!(a.seats.subagents_to_join(), []);
}

#[test]
fn a_subagent_joins_with_a_seat_of_its_own_under_its_main_runs() {
    let mut a = asked();
    let run = a.subagent(SESSION, "a1");
    let own = a.seats.writer(&run).unwrap();
    let main = a.join_main();

    let joined = a.join_under(&run).unwrap();

    let own = a.seat_of(own);
    assert_eq!(
        (joined.room, joined.personal_room_seat, joined.on),
        (main.room, own, JoinedOn::MainRunSeat(main.seat))
    );
    assert_ne!(joined.seat, main.seat);
    let (found, _) = joined_seats(&a.store, a.node.this(), &[own].into()).unwrap();
    assert_eq!(found, [joined]);
}

#[test]
fn no_run_joins_under_a_main_run_s_join_without_both_seats_or_twice() {
    let mut a = asked();
    let run = a.subagent(SESSION, "a1");
    assert_eq!(a.join_under(&run), None, "its main run joined no room");
    a.join_main();
    let unheld = RunKey {
        agent_id: Some("a2".to_owned()),
        ..run.clone()
    };
    assert_eq!(a.join_under(&unheld), None, "its run seat is not held here");
    a.join_under(&run).unwrap();
    let seats = a.store.seats().unwrap();

    assert_eq!(a.join_under(&run), None, "it joined already");
    assert_eq!(a.join_under(&main_run(SESSION)), None, "nor the main run");
    assert_eq!(a.store.seats().unwrap(), seats);
}

#[test]
fn a_subagents_join_that_fails_records_nothing_and_can_be_tried_again() {
    let mut a = asked();
    let (run, room) = (a.subagent(SESSION, "a1"), a.created.room);
    a.join_main();
    let seats = a.store.seats().unwrap();

    let failed = a
        .seats
        .join_under(&mut a.store, &a.node, &run, room, &mut Draws(0));

    assert!(matches!(failed, Err(IngestError::Key(_))), "{failed:?}");
    assert_eq!(a.store.seats().unwrap(), seats);
    assert_eq!(a.seats.subagents_to_join(), [(run.clone(), room)]);
    assert!(a.join_under(&run).is_some());
}

#[test]
fn a_join_not_recorded_once_its_key_is_minted_leaves_the_run_not_joined() {
    let mut a = asked();
    let (run, room) = (a.subagent(SESSION, "a1"), a.created.room);
    let writer = a.seats.writer(&main_run(SESSION)).unwrap();
    let ask = a.ask(a.seat_of(writer));

    let failed = a.seats.join(&mut a.store, &a.node, &ask, &mut Draws(1));

    assert!(matches!(failed, Err(IngestError::Admin(_))), "{failed:?}");
    assert_eq!(a.seats.subagents_to_join(), [], "the main run joined none");
    assert!(a.join(&ask).unwrap().is_some(), "the next try joins it");

    let (store, node) = (&mut a.store, &a.node);
    let failed = a.seats.join_under(store, node, &run, room, &mut Draws(1));

    assert!(matches!(failed, Err(IngestError::Admin(_))), "{failed:?}");
    assert_eq!(a.seats.subagents_to_join(), [(run.clone(), room)]);
    assert!(a.join_under(&run).is_some(), "the next try joins it");
}
