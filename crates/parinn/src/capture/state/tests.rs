use administration::act::{Act, record};
use administration::home::Home;
use administration::node::Node;
use key::random::OsEntropy;
use testkit::TempDir;

use super::*;

/// A home's open store, its node started.
fn started() -> (TempDir, Store, Node) {
    let dir = TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();

    (dir, store, node)
}

#[test]
fn capture_is_off_from_the_act_that_turns_it_off_until_the_one_that_turns_it_on() {
    let (_dir, mut store, node) = started();
    let device = node.device_writer();
    let mut state = CaptureState::default();
    assert!(!state.is_off(Some(&store), device), "no act turned it off");

    record(&mut store, &node, &Act::CaptureOff, &mut OsEntropy).unwrap();
    assert!(state.is_off(Some(&store), device));

    record(&mut store, &node, &Act::CaptureOn, &mut OsEntropy).unwrap();
    assert!(!state.is_off(Some(&store), device));
}

/// A round of live ingest runs every 100 ms, so it reads the acts again
/// only once the device seat's log grew.
#[test]
fn the_acts_are_read_again_only_once_the_device_seat_s_log_grew() {
    let (_dir, mut store, node) = started();
    let device = node.device_writer();
    let mut state = CaptureState {
        read_to: store.head(device).unwrap(),
        off: true,
    };
    assert!(state.is_off(Some(&store), device), "not read again");

    let ack = Act::CounterAck { through: None };
    record(&mut store, &node, &ack, &mut OsEntropy).unwrap();

    assert!(!state.is_off(Some(&store), device), "no act turned it off");
}

#[test]
fn what_was_read_last_stands_while_the_store_does_not_read() {
    let (dir, mut store, node) = started();
    let device = node.device_writer();
    let mut on = CaptureState::default();
    assert!(!on.is_off(Some(&store), device));
    record(&mut store, &node, &Act::CaptureOff, &mut OsEntropy).unwrap();
    let mut off = CaptureState::default();
    assert!(off.is_off(Some(&store), device));

    assert!(!on.is_off(None, device), "no store opened");
    assert!(off.is_off(None, device), "no store opened");
    let conn = rusqlite::Connection::open(dir.path().join(".parinn/store.db")).unwrap();
    conn.execute_batch("ALTER TABLE events RENAME TO gone")
        .unwrap();
    assert!(!on.is_off(Some(&store), device), "no events to read");
    assert!(off.is_off(Some(&store), device), "no events to read");
}
