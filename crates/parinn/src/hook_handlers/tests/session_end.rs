//! The `SessionEnd` hook handler (REC-28): it holds the harness
//! session's end observation, keeping no field of its input but the
//! harness session, and writes nothing to the agent.

use std::io;
use std::path::Path;

use super::*;

/// The hook budget of a handler that finds the store locked: it waits for
/// half of what is left, so a busy machine still has the rest to hold the
/// observation beside the store.
pub(super) const LOCKED_STORE_BUDGET: Duration = Duration::from_secs(4);

/// A `SessionEnd` hook input of `session` in Claude Code 2.1.296's
/// recorded shape.
pub(super) fn session_end(p: &Process, session: &str) -> String {
    json!({
        "session_id": session,
        "transcript_path": transcript_path(p, session),
        "cwd": "/w/app",
        "prompt_id": "42e901b2-9dbf-4f74-aa71-f03b443f2fee",
        "hook_event_name": "SessionEnd",
        "reason": "prompt_input_exit",
    })
    .to_string()
}

#[test]
fn a_session_end_holds_the_end_observation_keeping_its_harness_session_alone() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    store(&p).take_bindings(crate::tests::HARNESS).unwrap();
    fs::write(transcript_path(&p, "s1"), "0123456789abc").unwrap();

    let ran = hook(&mut p, "SessionEnd", |p| session_end(p, "s1"));

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    let held = held(&p);
    let end = &held.last().unwrap().observation;
    assert_eq!(
        end,
        &store::Observation {
            hook: "SessionEnd".into(),
            harness_session: "s1".into(),
            transcript_path: String::new(),
            cwd: String::new(),
            offset: Some(13),
            source: None,
            prompt_id: None,
            attended: false,
            ancestry: None,
            harness: None,
            at: NOW,
            hook_order: Some(2),
            worktree_digest: None,
            worktree_match: None,
        },
        "placed by the transcript its session binding names, after the start in hook order; \
         no path, no reason"
    );
    assert!(!stored(&p).contains("prompt_input_exit"));
}

#[test]
fn a_session_end_with_no_session_binding_holds_its_end_observation_unplaced() {
    let mut p = Process::new();

    let ran = hook(&mut p, "SessionEnd", |p| session_end(p, "s2"));

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    let held = held(&p);
    assert_eq!(held.len(), 1, "{held:?}");
    let end = &held[0].observation;
    assert_eq!(
        (end.hook.as_str(), end.harness_session.as_str(), end.offset),
        ("SessionEnd", "s2", None)
    );
}

#[test]
fn a_session_end_without_a_harness_session_holds_nothing_counted_and_audited() {
    let mut p = Process::new();

    let ran = hook(&mut p, "SessionEnd", |_| {
        json!({"hook_event_name": "SessionEnd", "reason": "clear"}).to_string()
    });

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(held(&p), Vec::new());
    assert!(
        entries(&p)
            .iter()
            .any(|(counter, d)| counter.as_deref() == Some("hook_failed")
                && d.contains("end observation not held: its hook input names no harness session")),
        "{:?}",
        entries(&p)
    );
}

#[test]
fn a_store_that_cannot_hold_the_end_observation_is_audited_and_the_hook_answers_empty() {
    for (break_it, detail) in [
        (None, "store could not be opened"),
        (
            Some("DROP TABLE hook_observations"),
            "taken session binding could not be read:",
        ),
        (
            Some(
                "CREATE TRIGGER refuse BEFORE INSERT ON hook_observations \
                 BEGIN SELECT RAISE(ABORT, 'refused'); END",
            ),
            "end observation could not be held:",
        ),
    ] {
        let mut p = Process::new();
        hook(&mut p, "SessionStart", |p| {
            session_start(p, "s1", "startup")
        });
        let path = p.parinn_home().join("store.db");
        match break_it {
            Some(sql) => rusqlite::Connection::open(&path)
                .unwrap()
                .execute_batch(sql)
                .unwrap(),
            None => {
                fs::remove_file(&path).unwrap();
                crate::tests::owner_only_dirs(&path);
            }
        }

        let ran = hook(&mut p, "SessionEnd", |p| session_end(p, "s1"));

        assert_eq!(ran, (EXIT_OK, String::new(), String::new()), "{detail}");
        let audited = entries(&p);
        assert!(
            audited
                .iter()
                .any(|(counter, d)| counter.as_deref() == Some("hook_failed")
                    && d.starts_with(detail)),
            "{detail}: {audited:?}"
        );
    }
}

#[test]
fn an_end_observation_whose_hook_order_cannot_be_taken_is_held_with_none_counted() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE UPDATE ON hook_orders \
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        )
        .unwrap();

    let ran = hook(&mut p, "SessionEnd", |p| session_end(p, "s1"));

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    let end = held(&p).pop().unwrap().observation;
    assert_eq!((end.hook.as_str(), end.hook_order), ("SessionEnd", None));
    let audited = entries(&p);
    assert!(
        audited.iter().any(
            |(counter, d)| counter.as_deref() == Some("hook_order_not_taken")
                && d.starts_with("hook order not taken:")
        ),
        "{audited:?}"
    );
}

#[test]
fn an_end_observation_is_kept_with_no_hook_order_while_the_store_stays_locked() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    p.hook_budget = Some(LOCKED_STORE_BUDGET);
    // Another hook handler keeps the store's write lock past the budget.
    let other = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();

    let ran = hook(&mut p, "SessionEnd", |p| session_end(p, "s1"));

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    let audited = entries(&p);
    assert!(
        audited.iter().any(
            |(counter, d)| counter.as_deref() == Some("hook_order_not_taken")
                && d.starts_with("hook order not taken:")
        ),
        "{audited:?}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let dir = p.parinn_home().join("held-observations");
        assert_eq!(mode(&dir), 0o700);
        for entry in fs::read_dir(&dir).unwrap() {
            assert_eq!(mode(&entry.unwrap().path()), 0o600);
        }
    }
    other.execute_batch("ROLLBACK").unwrap();
    assert_eq!(held(&p).len(), 1, "not in the store while it was locked");

    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s2", "startup")
    });

    let ends: Vec<_> = held(&p)
        .into_iter()
        .map(|h| h.observation)
        .filter(|o| o.hook == "SessionEnd")
        .collect();
    assert_eq!(ends.len(), 1, "{ends:?}");
    assert_eq!(
        (ends[0].harness_session.as_str(), ends[0].hook_order),
        ("s1", None)
    );
}

/// The directory of observations held beside the store, holding one file of `text`.
fn held_end(p: &Process, text: &str) -> PathBuf {
    held_end_named(p, "0011223344556677", text)
}

fn held_end_named(p: &Process, name: &str, text: &str) -> PathBuf {
    let dir = p.parinn_home().join("held-observations");
    crate::tests::owner_only_dirs(&dir);
    let path = dir.join(name);
    fs::write(&path, text).unwrap();
    #[cfg(unix)]
    fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    path
}

#[test]
fn a_held_end_observation_that_does_not_read_is_removed_counted_and_audited() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let path = held_end(&p, "{");
    let staged = held_end_named(&p, ".staged", "{");

    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s2", "startup")
    });

    assert!(!path.exists());
    assert!(
        path.with_file_name(".unread-0011223344556677").exists(),
        "kept aside"
    );
    assert!(staged.exists(), "half written");
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s3", "startup")
    });
    let audited = entries(&p);
    assert_eq!(audited.len(), 1, "counted once: {audited:?}");
    assert_eq!(audited[0].0.as_deref(), Some("hook_failed"));
    assert!(
        audited[0]
            .1
            .starts_with("an observation held beside the store does not read:"),
        "{audited:?}"
    );
}

#[test]
fn parinn_ingest_takes_a_held_end_observation() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let path = held_end(
        &p,
        r#"{"hook":"SessionEnd","harness_session":"s1","offset":3,"at":7}"#,
    );

    let transcript = p.transcript("{\"a\":1}\n");

    p.invoke(&["ingest", "--path", &transcript], &DEV);

    assert!(!path.exists());
    let end = held(&p)
        .into_iter()
        .map(|h| h.observation)
        .find(|o| o.hook == "SessionEnd")
        .unwrap();
    assert_eq!((end.offset, end.at, end.hook_order), (Some(3), 7, None));
}

#[test]
fn a_held_end_observation_the_store_cannot_take_stays_held() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let path = held_end(
        &p,
        r#"{"hook":"SessionEnd","harness_session":"s1","offset":null,"at":7}"#,
    );
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON hook_observations \
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        )
        .unwrap();

    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s2", "startup")
    });

    assert!(path.exists());
    let audited = entries(&p);
    assert!(
        audited
            .iter()
            .any(|(counter, d)| counter.as_deref() == Some("hook_failed")
                && d.starts_with("observation held beside the store could not be taken:")
                && d.contains("refused")),
        "{audited:?}"
    );
}

#[test]
fn an_end_observation_that_cannot_be_held_beside_a_locked_store_is_counted() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    p.hook_budget = Some(LOCKED_STORE_BUDGET);
    // A file sits where the directory of observations held beside the store goes.
    let taken = p.parinn_home().join("held-observations");
    fs::write(&taken, "").unwrap();
    #[cfg(unix)]
    fs::set_permissions(&taken, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let other = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();

    let ran = hook(&mut p, "SessionEnd", |p| session_end(p, "s1"));

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    let audited = entries(&p);
    assert!(
        audited
            .iter()
            .any(|(counter, d)| counter.as_deref() == Some("hook_failed")
                && d.starts_with("end observation could not be held:")),
        "{audited:?}"
    );
}

#[test]
fn parinn_status_counts_a_held_end_observation_that_does_not_read() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let path = held_end(&p, "{");

    p.invoke(&["status"], &DEV);

    assert!(!path.exists());
    assert!(
        entries(&p)
            .iter()
            .any(|(_, d)| d.starts_with("an observation held beside the store does not read:")),
        "{:?}",
        entries(&p)
    );
}

/// The details `held_beside::take_with` audits as it takes into `p`'s
/// store, removing each taken file with `remove`.
fn taken(p: &Process, store: &mut Store, remove: &dyn Fn(&Path) -> io::Result<()>) -> Vec<String> {
    taken_until(p, store, remove, &|| false)
}

/// [`taken`], stopping once `expired`.
fn taken_until(
    p: &Process,
    store: &mut Store,
    remove: &dyn Fn(&Path) -> io::Result<()>,
    expired: &dyn Fn() -> bool,
) -> Vec<String> {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let audited = std::cell::RefCell::new(Vec::new());
    held_beside::take_with(
        &home,
        store,
        &|o| audited.borrow_mut().push(format!("{o:?}")),
        remove,
        expired,
    );
    audited.into_inner()
}

#[test]
fn a_held_end_observation_taken_but_not_removed_is_counted() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    held_end(
        &p,
        r#"{"hook":"SessionEnd","harness_session":"s1","offset":null,"at":7}"#,
    );

    let audited = taken(&p, &mut store(&p), &|_| Err(io::Error::other("kept")));

    assert_eq!(held(&p).len(), 2);
    assert_eq!(audited.len(), 1, "{audited:?}");
    assert!(
        audited[0].contains("observation held beside the store taken but not removed:")
            && audited[0].contains("kept"),
        "{audited:?}"
    );
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "how long the take waits is what this test proves (NFR-02)"
)]
fn a_held_end_observation_behind_a_locked_store_waits_uncounted() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let path = held_end(
        &p,
        r#"{"hook":"SessionEnd","harness_session":"s1","offset":null,"at":7}"#,
    );
    held_end_named(
        &p,
        "8899aabbccddeeff",
        r#"{"hook":"SessionEnd","harness_session":"s1","offset":null,"at":8}"#,
    );
    // A store left at its usual wait, as a hook handler taking held observations has.
    let mut store = store(&p);
    let other = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();

    let started = std::time::Instant::now();
    let audited = taken(&p, &mut store, &|p| fs::remove_file(p));

    assert!(
        started.elapsed() < Duration::from_secs(2),
        "it waited for the lock: {:?}",
        started.elapsed()
    );
    assert_eq!(audited, Vec::<String>::new());
    assert!(path.exists());
    // The store waits as usual again once the take is over.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        other.execute_batch("ROLLBACK").unwrap();
    });
    assert_eq!(taken(&p, &mut store, &|p| fs::remove_file(p)).len(), 0);
    store
        .hold_unordered(&held(&p)[0].observation)
        .expect("the usual wait outlasts the lock");
}

#[test]
fn an_unreadable_held_end_observation_that_cannot_be_set_aside_is_counted() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let path = held_end(&p, "{");
    // A directory that is not empty sits where the file would be set aside.
    crate::tests::owner_only_dirs(&path.with_file_name(".unread-0011223344556677").join("x"));

    let audited = taken(&p, &mut store(&p), &|p| fs::remove_file(p));

    assert!(path.exists());
    assert!(
        audited
            .iter()
            .any(|a| a.contains("observation held beside the store could not be set aside:")),
        "{audited:?}"
    );
}

#[test]
fn held_end_observations_that_cannot_be_listed_are_counted() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let path = p.parinn_home().join("held-observations");
    fs::write(&path, "").unwrap();

    let audited = taken(&p, &mut store(&p), &|p| fs::remove_file(p));

    assert_eq!(audited.len(), 1, "{audited:?}");
    assert!(
        audited[0].contains("observations held beside the store could not be listed:"),
        "{audited:?}"
    );
}

#[test]
fn a_hook_handler_with_no_budget_left_takes_nothing_held_and_holds_its_own() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let path = held_end(
        &p,
        r#"{"hook":"SessionEnd","harness_session":"s1","offset":null,"at":7}"#,
    );
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let sources = Sources {
        configuration: p.dir.path().join("configuration.toml"),
        repository: None,
        managed: p.dir.path().join("managed"),
        running: configuration::source::OsUser::Known(u32::MAX),
    };
    let text = session_start(&p, "s1", "resume");
    // Its hook budget ends as it starts, so intake's share is nothing.
    let job = Job {
        hook: Hook::SessionStart,
        text: String::new(),
        home: None,
        os_home: None,
        now: NOW,
        attended: false,
        ancestry: || None,
        panics: false,
        hangs: false,
        user_git_config: None,
        deadline: now_instant(),
        write_margin: WRITE_MARGIN,
    };
    let decoded = hook::decode(Hook::SessionStart, &text).unwrap();

    Recording::new(&job, &home, &sources).record(&decoded, None);

    assert!(path.exists(), "left for a later opener");
    let held = held(&p);
    let [_, resumed] = held.as_slice() else {
        panic!("{held:?}");
    };
    assert_eq!(resumed.observation.source.as_deref(), Some("resume"));
}

#[test]
fn intake_stops_between_files_once_expired_and_the_rest_wait_uncounted() {
    let mut p = Process::new();
    hook(&mut p, "SessionStart", |p| {
        session_start(p, "s1", "startup")
    });
    let paths = [
        held_end(
            &p,
            r#"{"hook":"SessionEnd","harness_session":"s1","offset":null,"at":7}"#,
        ),
        held_end_named(
            &p,
            "8899aabbccddeeff",
            r#"{"hook":"SessionEnd","harness_session":"s1","offset":null,"at":8}"#,
        ),
    ];
    let waiting = || paths.iter().filter(|path| path.exists()).count();
    // Expired from the second file on.
    let checks = std::cell::Cell::new(0);

    let audited = taken_until(&p, &mut store(&p), &|p| fs::remove_file(p), &|| {
        checks.replace(checks.get() + 1) > 0
    });

    assert_eq!(audited, Vec::<String>::new());
    assert_eq!((held(&p).len(), waiting()), (2, 1));
    assert_eq!(
        taken(&p, &mut store(&p), &|p| fs::remove_file(p)),
        Vec::<String>::new()
    );
    assert_eq!((held(&p).len(), waiting()), (3, 0));
}

#[test]
fn intake_has_half_of_what_is_left_of_the_hook_budget() {
    let start = now_instant();
    let after = |millis| start + Duration::from_millis(millis);

    assert_eq!(held_beside::intake_ends(start, after(800)), after(400));
    assert_eq!(held_beside::intake_ends(after(800), start), after(800));
}
