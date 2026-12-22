//! A start observation whose `SessionStart` hook handler found the store
//! locked past its hook budget is held beside it, with no hook order, so
//! its harness session never counts as not having run (REC-28, REC-29).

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
    p.hook_budget = Some(Duration::from_millis(500));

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
