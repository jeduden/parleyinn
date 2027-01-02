//! A start observation whose `SessionStart` hook handler found the store
//! locked past its hook budget is held beside it, with no hook order, so
//! its harness session never counts as not having run (REC-28, REC-29).

use super::session_end::LOCKED_STORE_BUDGET;
use super::*;

#[test]
fn a_start_observation_is_kept_with_no_hook_order_while_the_store_stays_locked() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    fs::write(transcript_path(&p, "s1"), "0123456789").unwrap();
    // Another process keeps the store's write lock past the budget.
    let other = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    p.hook_budget = Some(LOCKED_STORE_BUDGET);

    let ran = hook(&mut p, "SessionStart", |p| session_start(p, "s1", "resume"));

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    let audited = entries(&p);
    assert!(
        audited.iter().any(
            |(counter, d)| counter.as_deref() == Some("hook_order_not_taken")
                && d.starts_with("hook order not taken:")
        ),
        "{audited:?}"
    );
    other.execute_batch("ROLLBACK").unwrap();
    assert_eq!(held(&p).len(), 1, "not in the store while it was locked");

    p.hook_budget = None;
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s2", "startup")
    });

    let held = held(&p);
    let [first, resumed, _] = held.as_slice() else {
        panic!("{held:?}");
    };
    assert_eq!(
        resumed.observation,
        store::Observation {
            source: Some("resume".into()),
            offset: Some(10),
            hook_order: None,
            ..first.observation.clone()
        },
        "all the store would have kept, but no hook order"
    );
}

#[test]
fn a_start_observation_held_beside_the_store_is_taken_with_all_it_held_but_a_hook_order() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let start = store::Observation {
        source: Some("resume".into()),
        attended: true,
        ancestry: Some((1, true)),
        harness: Some(42),
        offset: Some(10),
        hook_order: Some(9),
        worktree_digest: Some(store::WorktreeDigest {
            digest: "d1".into(),
            key: "k1".into(),
        }),
        ..held(&p)[0].observation.clone()
    };
    held_beside::leave(&home, &start).unwrap();

    held_beside::take(&home, &mut store(&p), &|o| panic!("{o:?}"));

    assert_eq!(
        held(&p)[1].observation,
        store::Observation {
            hook_order: None,
            ..start
        }
    );
}

#[test]
fn a_start_observation_the_store_refuses_is_audited_as_a_session_start_s() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    held_beside::leave(&home, &held(&p)[0].observation).unwrap();
    let mut store = store(&p);
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON hook_observations \
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        )
        .unwrap();
    let audited = std::cell::RefCell::new(Vec::new());

    held_beside::take(&home, &mut store, &|o| {
        audited.borrow_mut().push(format!("{o:?}"));
    });

    let audited = audited.into_inner();
    assert_eq!(audited.len(), 1, "{audited:?}");
    assert!(
        audited[0].contains("operation: \"hook SessionStart\""),
        "{audited:?}"
    );
}

#[test]
fn a_held_observation_of_no_start_or_end_hook_is_counted_and_set_aside() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let dir = p.parinn_home().join("held-observations");
    crate::tests::owner_only_dirs(&dir);
    let path = dir.join("0011223344556677");
    fs::write(&path, r#"{"hook":"Stop","harness_session":"s1","at":7}"#).unwrap();
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let audited = std::cell::RefCell::new(Vec::new());

    held_beside::take(&home, &mut store(&p), &|o| {
        audited.borrow_mut().push(format!("{o:?}"));
    });

    assert_eq!(held(&p).len(), 1);
    assert!(dir.join(".unread-0011223344556677").exists());
    let audited = audited.into_inner();
    assert_eq!(audited.len(), 1, "{audited:?}");
}
