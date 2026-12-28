//! When a round of live ingest takes no session binding.

use super::capture_off::sql;
use super::*;
use crate::repository_identity;
use crate::settings::tests::ctx_of;
use crate::tests::Process;

#[test]
fn without_a_harness_process_nothing_is_taken() {
    let f = Fixture::new();
    f.bind(SESSION, &f.main(), HARNESS);
    let mut running = f.running(None, None);

    running.look();

    assert!(running.sessions.is_empty());
    assert!(!f.shared.serving.load(Ordering::SeqCst));
}

#[test]
fn a_store_that_cannot_open_takes_no_binding_and_stops_auditing_no_remainder() {
    let f = Fixture::new();
    std::fs::write(f.main(), line(1, None)).unwrap();
    let store = f.home.store();
    std::fs::write(&store, "not a database, and longer than its header").unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&store, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let mut running = f.running(Some(HARNESS), None);

    running.look();
    assert!(running.sessions.is_empty());
    assert!(!f.shared.serving.load(Ordering::SeqCst));

    running.transcripts.insert(f.main(), 0);
    running.stop();
    // That it could not read the store is counted for whether capture is
    // on and for the merge (REC-25, I6), never as a remainder.
    assert_eq!(f.counted(), ["capture_unread", "segment_merge_failed"]);
}

/// I6: a round comes every 100 ms, so that it could not take them is
/// counted once until one can.
#[test]
fn rounds_that_cannot_take_the_session_bindings_leave_them_to_the_next_and_are_counted_once() {
    let f = Fixture::new();
    std::fs::write(f.main(), line(1, None)).unwrap();
    drop(Store::open(&f.home.store()).unwrap());
    let mut running = f.running(Some(HARNESS), None);

    for failures in 1..=2 {
        sql(&f, "ALTER TABLE hook_observations RENAME TO gone");
        running.look();
        running.look();
        assert_eq!(f.counted(), vec!["live_ingest_failed"; failures]);

        sql(&f, "ALTER TABLE gone RENAME TO hook_observations");
        running.look();
    }

    f.bind(SESSION, &f.main(), HARNESS);
    sql(&f, "ALTER TABLE hook_observations RENAME TO gone");
    running.look();
    assert!(running.sessions.is_empty());
    sql(&f, "ALTER TABLE gone RENAME TO hook_observations");
    running.look();
    assert_eq!(running.sessions.len(), 1);
}

/// I6: a node that does not read leaves the repositories of the session
/// bindings a round takes unbound, which is counted once for that round.
#[test]
fn a_round_whose_node_does_not_read_counts_that_it_binds_no_repository() {
    let f = Fixture::new();
    std::fs::write(f.main(), line(1, None)).unwrap();
    let mut running = f.running(Some(HARNESS), None);
    f.bind(SESSION, &f.main(), HARNESS);
    std::fs::remove_file(f.home.keys().join("device.key")).unwrap();

    running.look();
    running.look();

    let failed = f.counted();
    let binds = failed.iter().filter(|c| *c == "repository_bind_failed");
    assert_eq!(binds.count(), 1, "{failed:?}");
    assert_eq!(running.sessions.len(), 1, "it still takes the binding");
}

/// LANE-02: a session binding stays taken, and the next MCP server to start
/// binds the repository the failed round left unbound.
#[test]
fn the_next_server_start_binds_what_a_round_whose_node_did_not_read_left_unbound() {
    let f = Fixture::new();
    let app = f.dir.path().join("app");
    std::fs::create_dir_all(app.join(".git/refs/heads")).unwrap();
    std::fs::write(app.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    f.bind_in(SESSION, &f.main(), HARNESS, &app);
    let (key, aside) = (f.home.keys().join("device.key"), f.dir.path().join("key"));
    std::fs::rename(&key, &aside).unwrap();
    f.running(Some(HARNESS), None).bind();
    assert_eq!(f.counted(), ["repository_bind_failed"]);
    assert_eq!(repository_binds(&f), 0);
    std::fs::rename(&aside, &key).unwrap();

    let p = Process::new();
    let mut store = Store::open(&f.home.store()).unwrap();
    repository_identity::bind_observed(&ctx_of(&p), &f.home, &mut store);

    assert_eq!(repository_binds(&f), 1);
}

/// How many repository binds the record holds.
fn repository_binds(f: &Fixture) -> i64 {
    let conn = rusqlite::Connection::open(f.home.store()).unwrap();
    let count = "SELECT count(*) FROM events WHERE kind = 'repository_bind'";
    conn.query_row(count, [], |r| r.get(0)).unwrap()
}

/// I6: nor does a home whose node is gone leave them unbound unsaid.
#[test]
fn a_round_in_a_home_without_a_node_counts_that_it_binds_no_repository() {
    let f = Fixture::unstarted();
    std::fs::write(f.main(), line(1, None)).unwrap();
    f.bind(SESSION, &f.main(), HARNESS);
    let mut running = f.running(Some(HARNESS), None);

    running.bind();

    assert_eq!(f.counted(), ["repository_bind_failed"]);
    assert_eq!(running.sessions.len(), 1, "it still takes the binding");
}
