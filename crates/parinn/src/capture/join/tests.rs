use administration::act::{Act, event};
use administration::join::{JoinedSeat, joined_seats};
use administration::purge::{Scope, Selected, carry_out, select};
use record::id::{SeatId, WriterId};
use store::StoredSeat;

use super::*;
use crate::capture::held_run_seats;
use crate::capture::tests::{Fixture, HARNESS, SESSION, line};

/// An MCP server serving one main run, and a room its principal created.
struct Served {
    f: Fixture,
    running: Running,
    created: StoredSeat,
    /// The run's run seat in the personal room.
    seat: SeatId,
}

fn served() -> Served {
    let f = Fixture::new();
    std::fs::write(f.main(), line(1, None)).unwrap();
    f.bind(SESSION, &f.main(), HARNESS);
    let mut running = f.running(Some(HARNESS), None);
    running.begin_asks();
    running.bind();
    running.poll();
    let mut store = Store::open(&f.home.store()).unwrap();
    let node = Node::find(&f.home, &store).unwrap();
    let created = node
        .create_room(&f.home, &mut store, "release", &mut OsEntropy)
        .unwrap();
    let [(_, writer)] = &running.seats.runs()[..] else {
        panic!("it serves one run");
    };
    let seat = store.seat(*writer).unwrap().unwrap().seat;

    Served {
        f,
        running,
        created,
        seat,
    }
}

impl Served {
    fn store(&self) -> Store {
        Store::open(&self.f.home.store()).unwrap()
    }

    fn node(&self) -> Node {
        Node::find(&self.f.home, &self.store()).unwrap()
    }

    /// Records, in `writer`, an ask for the run seat `seat` to join the
    /// created room, whether or not an ask may be there.
    fn ask_in(&self, writer: WriterId, seat: SeatId) {
        let ask = Act::JoinAsk {
            room: self.created.room,
            personal_room_seat: seat,
        };
        let event = event(&ask, &mut OsEntropy).unwrap();
        self.store().append(writer, &[event]).unwrap();
    }

    fn joined(&self) -> Vec<JoinedSeat> {
        joined_seats(&self.store(), self.node().this(), &[self.seat].into())
            .unwrap()
            .0
    }

    fn execute(&self, sql: &str) {
        rusqlite::Connection::open(self.f.home.store())
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }
}

#[test]
fn an_ask_for_a_run_this_server_serves_joins_it_at_the_next_poll() {
    let mut s = served();
    assert_eq!(s.joined(), []);
    s.ask_in(s.created.writer, s.seat);

    s.running.poll();

    let joined = s.joined();
    assert_eq!(joined.len(), 1);
    assert_eq!(joined[0].room, s.created.room);
    assert!(s.f.counted().is_empty(), "{:?}", s.f.counted());
    s.running.poll();
    s.ask_in(s.created.writer, s.seat);
    s.running.poll();
    assert_eq!(s.joined(), joined, "a run joins a room once");
}

/// ADM-02: a join is an event of the run, so while capture is off its ask
/// waits, and the run joins once capture is on again.
#[test]
fn an_ask_taken_while_capture_is_off_joins_its_run_once_capture_is_on() {
    let mut s = served();
    let take = |s: &Served, act| {
        administration::act::record(&mut s.store(), &s.node(), act, &[], &mut OsEntropy).unwrap()
    };
    take(&s, &Act::CaptureOff);
    s.ask_in(s.created.writer, s.seat);

    s.running.look();

    assert_eq!(s.joined(), []);
    take(&s, &Act::CaptureOn);
    s.running.look();
    assert_eq!(s.joined().len(), 1);
    assert!(s.f.counted().is_empty(), "{:?}", s.f.counted());
}

/// REC-09: the settings decide where each event recorded with a join keeps
/// its content, and the join reads back from there.
#[test]
fn a_join_keeps_to_the_payload_threshold() {
    let mut s = served();
    s.running.capture.inputs.payload.payload_threshold = 1;
    s.ask_in(s.created.writer, s.seat);
    let from = s.store().recorded_to().unwrap();

    s.running.poll();

    assert_eq!(s.joined().len(), 1);
    let store = s.store();
    for kind in [
        EventKind::JoinRequest,
        EventKind::Join,
        EventKind::CertificateRecord,
    ] {
        let (found, _) = store.recorded_past(from, kind).unwrap();
        let [Ok((address, _))] = found.as_slice() else {
            panic!("one {kind:?} is recorded with the join: {found:?}");
        };
        let event = store.event(*address).unwrap().unwrap();
        assert!(event.payload.is_some(), "{kind:?} is kept inline");
    }
}

#[test]
fn an_ask_a_purge_erased_before_this_server_looked_still_joins_its_run() {
    let mut s = served();
    let mut store = s.store();
    let pin = Act::PinAdd {
        room: s.created.room.to_string(),
        pin_type: "constraint".to_owned(),
        priority: 1,
        text: "A pin of the room.".to_owned(),
    };
    let pin = event(&pin, &mut OsEntropy).unwrap();
    store.append(s.created.writer, &[pin]).unwrap();
    s.ask_in(s.created.writer, s.seat);
    let Selected::Ready(all) = select(&store, &Scope::Room(s.created.room)).unwrap() else {
        panic!("the purge of a created room was refused");
    };
    carry_out(&mut store, &s.node(), &all.plans, None, &[], &mut OsEntropy).unwrap();

    s.running.poll();

    assert_eq!(s.joined().len(), 1);
    assert!(s.f.counted().is_empty(), "{:?}", s.f.counted());
}

#[test]
fn an_act_that_does_not_read_is_counted_and_keeps_no_later_ask_from_its_run() {
    let mut s = served();
    s.ask_in(s.created.writer, s.seat);
    s.execute("UPDATE events SET content = '{' WHERE kind = 'principal_act'");
    s.ask_in(s.created.writer, s.seat);

    s.running.poll();
    s.running.poll();

    assert_eq!(s.joined().len(), 1);
    assert_eq!(s.f.counted(), ["join_refused"], "counted once");
}

/// I6: a principal act whose address does not read asks for no join anyone
/// can take up; it is counted, and hides no later ask from this server.
#[test]
fn an_act_whose_address_does_not_read_is_counted_and_keeps_no_later_ask_from_its_run() {
    let mut s = served();
    s.ask_in(s.created.writer, s.seat);
    s.ask_in(s.created.writer, s.seat);
    s.execute(
        "UPDATE events SET seq = 0 WHERE rowid = (SELECT min(rowid) FROM events \
         WHERE kind = 'principal_act' AND content LIKE '%join_ask%')",
    );

    s.running.poll();
    s.running.poll();

    assert_eq!(s.joined().len(), 1);
    assert_eq!(s.f.counted(), ["join_refused"], "counted once");
}

/// LANE-23, I6: an ask that does not say which run, which room or what it
/// covers joins no run, and is counted.
#[test]
fn an_ask_that_does_not_read_as_one_joins_no_run_and_is_counted_once() {
    for field in ["room", "personal_room_seat", "covers"] {
        let mut s = served();
        s.ask_in(s.created.writer, s.seat);
        s.execute(&format!(
            "UPDATE events SET content = json_set(content, '$.{field}', 'x') \
             WHERE kind = 'principal_act' AND content LIKE '%join_ask%'"
        ));

        s.running.poll();
        s.running.poll();

        assert_eq!(s.joined(), [], "{field}");
        assert_eq!(s.f.counted(), ["join_refused"], "{field}");
    }
}

#[test]
fn an_ask_for_a_run_another_server_serves_is_left_to_it() {
    let mut s = served();
    let elsewhere = SeatId::derive(&s.node().personal_room(), &[7; 32]);
    s.ask_in(s.created.writer, elsewhere);

    s.running.poll();

    assert!(s.store().joined_seats(None).unwrap().is_empty());
    assert!(s.running.asks.waiting.is_empty());
    assert!(s.f.counted().is_empty());
}

#[test]
fn an_ask_outside_the_rooms_device_seat_joins_no_run_and_is_counted_once() {
    let mut s = served();
    s.ask_in(s.node().device_writer(), s.seat);

    s.running.poll();
    s.running.poll();

    assert_eq!(s.joined(), []);
    assert_eq!(s.f.counted(), ["join_refused"]);
}

/// OPS-01, I6: each try that fails is a case of its own.
#[test]
fn a_join_that_cannot_be_recorded_is_tried_each_second_and_each_failure_counted() {
    let mut s = served();
    s.ask_in(s.created.writer, s.seat);
    s.execute(
        "CREATE TRIGGER refuse BEFORE INSERT ON events WHEN NEW.kind = 'join' \
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    );

    for (now, failures) in [(1, 1), (1, 1), (2, 2)] {
        s.f.at(now);
        s.running.poll();
        assert_eq!(s.f.counted(), vec!["join_refused"; failures]);
    }

    assert_eq!(s.joined(), []);
    s.execute("DROP TRIGGER refuse");
    s.f.at(3);
    s.running.poll();
    assert_eq!(s.joined().len(), 1);
    assert_eq!(s.f.counted().len(), 2);
}

#[test]
fn asks_that_cannot_be_read_are_looked_for_each_second_and_each_failure_counted() {
    let mut s = served();
    s.ask_in(s.created.writer, s.seat);
    let store = s.f.home.store();
    let aside = store.with_extension("aside");
    std::fs::rename(&store, &aside).unwrap();
    std::fs::create_dir(&store).unwrap();

    for (now, failures) in [(1, 1), (1, 1), (2, 2)] {
        s.f.at(now);
        s.running.take_up_asks();
        assert_eq!(s.f.counted(), vec!["join_refused"; failures]);
    }

    std::fs::remove_dir(&store).unwrap();
    std::fs::rename(&aside, &store).unwrap();
    s.f.at(3);
    s.running.take_up_asks();
    assert_eq!(s.joined().len(), 1, "read once they can be");
    assert_eq!(s.f.counted().len(), 2);
}

#[test]
fn a_server_that_serves_no_run_looks_for_no_ask() {
    let f = Fixture::unstarted();
    std::fs::create_dir(f.home.store()).unwrap();
    let mut running = f.running(Some(HARNESS), None);

    running.take_up_asks();

    assert!(f.counted().is_empty());
}

#[test]
fn a_server_reads_no_ask_recorded_before_it_started() {
    let s = served();
    s.ask_in(s.created.writer, s.seat);
    let mut next = s.f.running(Some(HARNESS), None);

    next.begin_asks();

    let read = next.asks.read;
    let (acts, _) = s
        .store()
        .recorded_past(read, EventKind::PrincipalAct)
        .unwrap();
    assert!(acts.is_empty());
    let every = s
        .store()
        .recorded_past(RecordedTo::default(), EventKind::PrincipalAct)
        .unwrap();
    assert_eq!(every.0.len(), 1, "the ask is in the record");
}

/// The writers of the run seats whose keys `running` holds.
fn held_by(running: &Running) -> Vec<WriterId> {
    let runs = running.seats.runs().into_iter();

    runs.map(|(_, writer)| writer).collect()
}

#[test]
fn a_run_seat_is_named_in_the_start_marker_once_the_server_holds_its_key() {
    let f = Fixture::new();
    f.bind(SESSION, &f.main(), HARNESS);
    let mut running = f.running(Some(HARNESS), None);
    running.bind();
    running.poll();
    assert_eq!(crate::capture::served(&f.home), [f.main()]);
    assert_eq!(held_run_seats(&f.home), (vec![], 0));

    std::fs::write(f.main(), line(1, None)).unwrap();
    running.poll();

    let held = held_by(&running);
    assert_eq!(held.len(), 1);
    assert_eq!(held_run_seats(&f.home), (held, 0));
    assert_eq!(crate::capture::served(&f.home), [f.main()]);
}

#[test]
fn a_start_marker_is_tried_each_second_until_written_and_each_failure_counted() {
    let f = Fixture::new();
    std::fs::write(f.main(), line(1, None)).unwrap();
    f.bind(SESSION, &f.main(), HARNESS);
    let mut running = f.running(Some(HARNESS), None);
    let markers = f.home.root().join(crate::capture::MARKERS);
    std::fs::write(&markers, "no directory").unwrap();
    running.bind();
    for (now, failures) in [(1, 1), (1, 1), (2, 2)] {
        f.at(now);
        running.poll();
        assert_eq!(f.counted(), vec!["start_marker_unwritten"; failures]);
    }
    assert_eq!(held_run_seats(&f.home), (vec![], 0));

    std::fs::remove_file(&markers).unwrap();
    f.at(3);
    running.poll();

    assert_eq!(held_run_seats(&f.home), (held_by(&running), 0));
    assert_eq!(crate::capture::served(&f.home), [f.main()]);
    assert_eq!(f.counted().len(), 2);
}

/// I6: a server that cannot tell where the record ends looks at all of it,
/// so that no ask is missed, and says so.
#[test]
fn a_record_whose_end_cannot_be_read_is_looked_at_whole_and_counted() {
    let mut s = served();
    s.ask_in(s.created.writer, s.seat);
    s.running.begin_asks();
    s.execute("ALTER TABLE events RENAME TO moved");
    s.running.begin_asks();
    s.execute("ALTER TABLE moved RENAME TO events");

    s.running.poll();

    assert_eq!(s.joined().len(), 1, "an ask before the server began");
    let entries = audit::log::Log::new(s.f.home.audit()).entries().unwrap();
    let said: Vec<_> = entries.iter().map(|e| e.detail.as_str()).collect();
    assert!(
        said.contains(&"how far the record goes could not be read; every ask in it is looked at"),
        "{said:?}"
    );
}
