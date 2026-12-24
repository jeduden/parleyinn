use administration::act::{Act, record};
use administration::home::Home;
use administration::node::Node;
use key::random::OsEntropy;
use store::StoreError;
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

/// Whether capture is off as `state` reads it again in `store`.
#[track_caller]
fn off_in(state: &mut CaptureState, store: &Store, device: WriterId) -> bool {
    let read = state.read(store, device);
    let unread = state.keep(read);
    assert!(unread.is_none(), "{unread:?}");

    state.is_off()
}

/// Why a store did not open.
fn unopened() -> AdminError {
    AdminError::Store(StoreError::Corrupt {
        address: None,
        what: "it holds no schema".to_owned(),
    })
}

#[test]
fn capture_is_off_from_the_act_that_turns_it_off_until_the_one_that_turns_it_on() {
    let (_dir, mut store, node) = started();
    let device = node.device_writer();
    let mut state = CaptureState::default();
    assert!(!off_in(&mut state, &store, device), "no act turned it off");

    record(&mut store, &node, &Act::CaptureOff, &mut OsEntropy).unwrap();
    assert!(off_in(&mut state, &store, device));

    record(&mut store, &node, &Act::CaptureOn, &mut OsEntropy).unwrap();
    assert!(!off_in(&mut state, &store, device));
}

/// REC-09: the acts that turn capture off and on lie in the log itself,
/// so a server that starts once the content of a large one is lost still
/// reads them.
#[test]
fn the_lost_content_of_a_large_act_does_not_hide_whether_capture_is_off() {
    let (dir, mut store, node) = started();
    let device = node.device_writer();
    let large = Act::PinAdd {
        room: "r".to_owned(),
        pin_type: "constraint".to_owned(),
        priority: 1,
        text: "x".repeat(9000),
    };
    record(&mut store, &node, &large, &mut OsEntropy).unwrap();
    std::fs::remove_dir_all(dir.path().join(".parinn/payloads")).unwrap();
    let mut state = CaptureState::default();

    assert!(!off_in(&mut state, &store, device), "no act turned it off");
    record(&mut store, &node, &Act::CaptureOff, &mut OsEntropy).unwrap();
    assert!(off_in(&mut state, &store, device));
}

/// A round of live ingest runs every 100 ms, so it reads the acts again
/// only once the device seat's log grew.
#[test]
fn the_acts_are_read_again_only_once_the_device_seat_s_log_grew() {
    let (_dir, mut store, node) = started();
    let device = node.device_writer();
    let mut state = CaptureState {
        last: Some(LastRead {
            to: store.head(device).unwrap(),
            off: true,
        }),
        unread: false,
    };
    assert!(off_in(&mut state, &store, device), "not read again");

    let ack = Act::CounterAck { through: None };
    record(&mut store, &node, &ack, &mut OsEntropy).unwrap();

    assert!(!off_in(&mut state, &store, device), "no act turned it off");
}

#[test]
fn what_was_read_last_stands_while_the_store_does_not_read() {
    let (dir, mut store, node) = started();
    let device = node.device_writer();
    let mut on = CaptureState::default();
    assert!(!off_in(&mut on, &store, device));
    record(&mut store, &node, &Act::CaptureOff, &mut OsEntropy).unwrap();
    let mut off = CaptureState::default();
    assert!(off_in(&mut off, &store, device));

    for state in [&mut on, &mut off] {
        state.keep(Err(unopened()));
    }
    assert_eq!(
        (on.is_off(), off.is_off()),
        (false, true),
        "no store opened"
    );

    let conn = rusqlite::Connection::open(dir.path().join(".parinn/store.db")).unwrap();
    conn.execute_batch("ALTER TABLE events RENAME TO gone")
        .unwrap();
    for state in [&mut on, &mut off] {
        let read = state.read(&store, device);
        assert!(matches!(read, Err(AdminError::Store(_))), "{read:?}");
        state.keep(read);
    }
    assert_eq!((on.is_off(), off.is_off()), (false, true), "no events read");
}

/// `parinn uninstall` may have turned capture off before the server
/// started, so what it could not read yet is never taken as on (ADM-02).
#[test]
fn capture_counts_as_off_until_it_is_read_a_first_time() {
    let (_dir, store, node) = started();
    let device = node.device_writer();
    let mut state = CaptureState::default();
    assert!(state.is_off());

    state.keep(Err(unopened()));
    assert!(state.is_off(), "no store opened");

    assert!(!off_in(&mut state, &store, device), "no act turned it off");
}

/// I6: a round runs every 100 ms, so why one could not read the state is
/// given once, and again only after a round that could. It is given as the
/// error it is, its cause with it (ENG-04).
#[test]
fn why_it_does_not_read_is_given_once_until_it_reads_again() {
    let (_dir, store, node) = started();
    let device = node.device_writer();
    let mut state = CaptureState::default();

    for _ in 0..2 {
        let why = state.keep(Err(unopened()));
        assert!(
            matches!(why, Some(AdminError::Store(StoreError::Corrupt { .. }))),
            "{why:?}"
        );
        let again = state.keep(Err(unopened()));
        assert!(again.is_none(), "{again:?}");
        assert!(!off_in(&mut state, &store, device));
    }
}
