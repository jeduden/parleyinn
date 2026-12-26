use administration::act::{Act, record};
use administration::home::Home;
use administration::node::Node;
use administration::node_identity::IdentitySource;
use key::random::OsEntropy;
use store::StoreError;
use testkit::TempDir;

use super::*;

/// A home, its node identity read from a file beside it, its open store
/// and its node started.
fn started() -> (TempDir, Home, Store, Node) {
    let dir = TempDir::new().unwrap();
    let id = dir.path().join("machine-id");
    std::fs::write(&id, "first").unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![id]));
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();

    (dir, home, store, node)
}

/// The node of `home` started again after its node identity changed, in a
/// new device seat (REC-24).
fn restarted_elsewhere(dir: &TempDir, home: &Home, store: &mut Store) -> Node {
    std::fs::write(dir.path().join("machine-id"), "second").unwrap();
    let node = Node::open(home, store, &mut OsEntropy).unwrap();
    assert!(node.identity_change().is_some());

    node
}

/// Whether capture is off as `state` reads it again in `store`.
#[track_caller]
fn off_in(state: &mut CaptureState, home: &Home, store: &Store) -> bool {
    let read = state.read(home, store);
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
    let (_dir, home, mut store, node) = started();
    let mut state = CaptureState::default();
    assert!(!off_in(&mut state, &home, &store), "no act turned it off");

    record(&mut store, &node, &Act::CaptureOff, &[], &mut OsEntropy).unwrap();
    assert!(off_in(&mut state, &home, &store));

    record(&mut store, &node, &Act::CaptureOn, &[], &mut OsEntropy).unwrap();
    assert!(!off_in(&mut state, &home, &store));
}

/// REC-09: the acts that turn capture off and on lie in the log itself,
/// so a server that starts once the content of a large one is lost still
/// reads them.
#[test]
fn the_lost_content_of_a_large_act_does_not_hide_whether_capture_is_off() {
    let (dir, home, mut store, node) = started();
    let large = Act::PinAdd {
        room: "r".to_owned(),
        pin_type: "constraint".to_owned(),
        priority: 1,
        text: "x".repeat(9000),
    };
    record(&mut store, &node, &large, &[], &mut OsEntropy).unwrap();
    std::fs::remove_dir_all(dir.path().join(".parinn/payloads")).unwrap();
    let mut state = CaptureState::default();

    assert!(!off_in(&mut state, &home, &store), "no act turned it off");
    record(&mut store, &node, &Act::CaptureOff, &[], &mut OsEntropy).unwrap();
    assert!(off_in(&mut state, &home, &store));
}

/// A round of live ingest runs every 100 ms, so it reads the acts again
/// only once the device seat's log grew.
#[test]
fn the_acts_are_read_again_only_once_the_device_seat_s_log_grew() {
    let (_dir, home, mut store, node) = started();
    let device = node.device_writer();
    let mut state = CaptureState {
        last: Some(LastRead {
            device: Some(device),
            seats: Some(store.seat_count().unwrap()),
            to: store.head(device).unwrap(),
            off: true,
        }),
        unread: false,
    };
    assert!(off_in(&mut state, &home, &store), "not read again");

    let ack = Act::CounterAck { through: None };
    record(&mut store, &node, &ack, &[], &mut OsEntropy).unwrap();

    assert!(!off_in(&mut state, &home, &store), "no act turned it off");
}

#[test]
fn what_was_read_last_stands_while_the_store_does_not_read() {
    let (dir, home, mut store, node) = started();
    let mut on = CaptureState::default();
    assert!(!off_in(&mut on, &home, &store));
    record(&mut store, &node, &Act::CaptureOff, &[], &mut OsEntropy).unwrap();
    let mut off = CaptureState::default();
    assert!(off_in(&mut off, &home, &store));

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
        let read = state.read(&home, &store);
        assert!(matches!(read, Err(AdminError::Store(_))), "{read:?}");
        state.keep(read);
    }
    assert_eq!((on.is_off(), off.is_off()), (false, true), "no events read");
}

/// `parinn uninstall` may have turned capture off before the server
/// started, so what it could not read yet is never taken as on (ADM-02).
#[test]
fn capture_counts_as_off_until_it_is_read_a_first_time() {
    let (_dir, home, store, _node) = started();
    let mut state = CaptureState::default();
    assert!(state.is_off());

    state.keep(Err(unopened()));
    assert!(state.is_off(), "no store opened");

    assert!(!off_in(&mut state, &home, &store), "no act turned it off");
}

/// I6: a round runs every 100 ms, so why one could not read the state is
/// given once, and again only after a round that could. It is given as the
/// error it is, its cause with it (ENG-04).
#[test]
fn why_it_does_not_read_is_given_once_until_it_reads_again() {
    let (_dir, home, store, _node) = started();
    let mut state = CaptureState::default();

    for _ in 0..2 {
        let why = state.keep(Err(unopened()));
        assert!(
            matches!(why, Some(AdminError::Store(StoreError::Corrupt { .. }))),
            "{why:?}"
        );
        let again = state.keep(Err(unopened()));
        assert!(again.is_none(), "{again:?}");
        assert!(!off_in(&mut state, &home, &store));
    }
}

/// REC-24: a node identity change starts a new device seat, which holds
/// the acts from then on, though the server started with the old one.
#[test]
fn after_a_node_identity_change_the_acts_are_read_in_the_new_device_seat() {
    let (dir, home, mut store, node) = started();
    let first = node.device_writer();
    let mut state = CaptureState::default();
    assert!(!off_in(&mut state, &home, &store));

    let node = restarted_elsewhere(&dir, &home, &mut store);
    assert_ne!(node.device_writer(), first);
    assert!(!off_in(&mut state, &home, &store), "no act yet");
    record(&mut store, &node, &Act::CaptureOff, &[], &mut OsEntropy).unwrap();
    assert!(off_in(&mut state, &home, &store));

    record(&mut store, &node, &Act::CaptureOn, &[], &mut OsEntropy).unwrap();
    assert!(!off_in(&mut state, &home, &store));
}

/// Both device seats' logs may end at the same seq, so what was read of
/// one never stands for the other.
#[test]
fn what_was_read_of_one_device_seat_does_not_stand_for_another() {
    let (dir, home, mut store, node) = started();
    let first = node.device_writer();
    record(&mut store, &node, &Act::CaptureOff, &[], &mut OsEntropy).unwrap();
    let mut state = CaptureState::default();
    assert!(off_in(&mut state, &home, &store));

    let node = restarted_elsewhere(&dir, &home, &mut store);
    let ack = Act::CounterAck { through: None };
    record(&mut store, &node, &ack, &[], &mut OsEntropy).unwrap();
    assert_eq!(
        store.head(node.device_writer()).unwrap(),
        store.head(first).unwrap()
    );

    assert!(!off_in(&mut state, &home, &store));
}

/// ADM-06: once `parinn uninstall` removed the device key, the current
/// device seat still says it, one a node identity change replaced does not,
/// for a server that knew the replaced one and for one that starts then.
#[test]
fn without_the_device_key_the_acts_are_read_in_the_current_device_seat() {
    let (dir, home, mut store, before) = started();
    let mut known = CaptureState::default();
    assert!(!off_in(&mut known, &home, &store));
    record(&mut store, &before, &Act::CaptureOff, &[], &mut OsEntropy).unwrap();
    let node = restarted_elsewhere(&dir, &home, &mut store);
    std::fs::remove_file(home.keys().join("device.key")).unwrap();
    let mut started_now = CaptureState::default();

    for (act, off) in [
        (None, false),
        (Some(Act::CaptureOff), true),
        (Some(Act::CaptureOn), false),
    ] {
        if let Some(act) = &act {
            record(&mut store, &node, act, &[], &mut OsEntropy).unwrap();
        }
        assert_eq!(off_in(&mut known, &home, &store), off, "{act:?}");
        assert_eq!(off_in(&mut started_now, &home, &store), off, "{act:?}");
    }
}

/// Before the node's first start no act turned capture off.
#[test]
fn capture_is_on_in_a_store_that_holds_no_device_seat() {
    let dir = TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();
    let store = Store::open(&home.store()).unwrap();

    assert!(!off_in(&mut CaptureState::default(), &home, &store));
}

/// I6: seats that cannot be counted, and seats that do not tell which is
/// the current device seat, are failures to say, never capture on or off.
#[test]
fn a_device_seat_that_cannot_be_looked_up_leaves_what_was_read_last() {
    type Break = fn(&Home);
    let breaks: [(&str, Break); 2] = [
        ("no seats", |home| {
            let conn = rusqlite::Connection::open(home.store()).unwrap();
            conn.execute_batch("ALTER TABLE seats RENAME TO gone")
                .unwrap();
        }),
        ("no certificate that reads", |home| {
            std::fs::remove_file(home.keys().join("device.key")).unwrap();
            let conn = rusqlite::Connection::open(home.store()).unwrap();
            conn.execute_batch("UPDATE seats SET certificate = '{}'")
                .unwrap();
        }),
    ];
    for (what, broken) in breaks {
        let (_dir, home, store, _node) = started();
        let mut known = CaptureState::default();
        assert!(!off_in(&mut known, &home, &store), "{what}");
        // The seat that joined makes the next round look for the node again.
        known.last.as_mut().unwrap().seats = None;
        broken(&home);

        for (mut state, off) in [(CaptureState::default(), true), (known, false)] {
            let read = state.read(&home, &store);

            assert!(read.is_err(), "{what}: {read:?}");
            assert!(state.keep(read).is_some(), "{what}");
            assert_eq!(state.is_off(), off, "{what}");
        }
    }
}

/// A start records its new device seat before it places the device key, so
/// a round between the two still finds the old one: the node is looked for
/// again until the start is finished.
#[test]
fn a_round_amid_a_node_identity_change_does_not_settle_on_the_old_device_seat() {
    let (dir, home, mut store, _) = started();
    let (key, aside) = (home.keys().join("device.key"), dir.path().join("aside"));
    std::fs::copy(&key, &aside).unwrap();
    let node = restarted_elsewhere(&dir, &home, &mut store);
    let new_key = std::fs::read(&key).unwrap();
    std::fs::copy(&aside, &key).unwrap();
    std::fs::write(home.staged(), "change").unwrap();
    let mut state = CaptureState::default();
    assert!(!off_in(&mut state, &home, &store));

    std::fs::write(&key, new_key).unwrap();
    std::fs::remove_file(home.staged()).unwrap();
    record(&mut store, &node, &Act::CaptureOff, &[], &mut OsEntropy).unwrap();

    assert!(off_in(&mut state, &home, &store));
}
