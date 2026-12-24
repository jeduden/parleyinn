//! What the record binds a result `make` signs to: its tree, another
//! commit's, or none, as the record stood when `make` began (REC-27,
//! ENG-42).

use super::*;

#[test]
fn a_result_live_ingest_recorded_with_its_worktree_matches_is_bound_to_its_tree() {
    let w = World::recorded_by(Some(TREE), 2, By::Live);
    let key = w.p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        DeviceKey::fetch(home.key_store().as_ref(), &Entry::device())
            .unwrap()
            .public()
    });
    let store = Store::open_read_only(&w.p.parinn_home().join("store.db")).unwrap();
    let origins: Vec<_> = administration::origin::derive(&store, &key)
        .unwrap()
        .into_values()
        .collect();
    assert!(
        !origins.contains(&administration::origin::Origin::Ingested),
        "no ingest seat: {origins:?}"
    );
    drop(store);

    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    let results = &json(&receipt)["body"]["results"];
    assert_eq!(results[0]["evidence_class"], "own check", "{receipt}");
    assert_eq!(results[0]["tree"], TREE);
    assert!(!err.contains("unbound"), "{err}");
}

#[test]
fn a_result_bound_to_another_tree_is_no_result_of_this_commit() {
    let w = World::bound(&TREE.replace('2', "3"));

    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(json(&receipt)["body"]["results"], serde_json::json!([]));
    assert!(!err.contains("unbound"), "it is no claim either: {err}");
    let why = "a result bound to another commit's tree is no result of this commit";
    assert_eq!(
        counted(&w.p, "result_receipt_other_tree"),
        [format!("{why} fmt"), format!("{why} lint")],
        "each left out, counted and keyed by its check (I6)"
    );
}

#[test]
fn make_signs_every_check_a_gap_when_its_store_will_not_open_and_counts_it() {
    let w = World::new();
    let home = w.p.parinn_home();
    for wal in ["store.db-wal", "store.db-shm"] {
        let _ = fs::remove_file(home.join(wal));
    }
    fs::write(home.join("store.db"), b"not a database, not even empty").unwrap();

    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(json(&receipt)["body"]["results"], serde_json::json!([]));
    let why = "the record's store could not be opened, so every check is a gap";
    assert!(
        err.contains(&format!("parinn result-receipt make: {why}: ")),
        "{err}"
    );
    assert_eq!(counted(&w.p, "result_receipt_record_unread"), [why]);
}

#[test]
fn make_reads_the_record_as_it_stood_when_its_read_began() {
    let w = World::new();
    let commands = planned_commands(&w);
    let key = w.p.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        DeviceKey::fetch(home.key_store().as_ref(), &Entry::device())
            .unwrap()
            .public()
    });
    let lines: String = [
        bash(1, &commands[0], false),
        bash(2, &commands[1], true),
        bash(3, &commands[0], false),
    ]
    .concat()
    .iter()
    .map(|l| format!("{l}\n"))
    .collect();
    let store = Store::open_read_only(&w.p.parinn_home().join("store.db")).unwrap();

    let read = read_record(&store, &key, &commands, &mut || {
        let path = w.p.transcript(&lines);
        let (code, _, err) = w.p.invoke(&["ingest", "--path", &path], &DEV);
        assert_eq!(code, EXIT_OK, "{err}");
    })
    .unwrap();

    assert_eq!(
        read.candidates[0].len(),
        1,
        "the call ingested meanwhile is unread"
    );
    let later = read_record(&store, &key, &commands, &mut || {}).unwrap();
    assert_eq!(later.candidates[0].len(), 2, "a later read finds it");
}

/// Each check's call is in a transcript of its own, so `make` finds both
/// results only by ingesting both; each run's call then leaves the
/// other's result unordered, and so unbound.
#[test]
fn make_ingests_every_transcript_before_it_reads_the_record() {
    let p = Process::new();
    for (session, n) in [("t", 1), ("s", 2)] {
        let matched = both_sides(&format!("toolu_fixture{n}"), TREE);
        worktree_matches::tests::hold(&p, session, "/w/app", &matched);
    }
    let w = World { p };
    let commands = planned_commands(&w);
    let projects = w.p.dir.path().join(".claude").join("projects").join("p");
    fs::create_dir_all(&projects).unwrap();
    for (session, n, failing) in [("t", 1, false), ("s", 2, true)] {
        let lines: String = bash(n, &commands[n as usize - 1], failing)
            .iter()
            .map(|l| format!("{l}\n"))
            .collect();
        fs::write(projects.join(format!("{session}.jsonl")), lines).unwrap();
    }

    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_fresh_unbound_claims(&json(&receipt)["body"]["results"], &[true, false]);
    for name in ["fmt", "lint"] {
        let why = "a tool call of another run cannot be ordered against it";
        assert!(
            err.contains(&format!("unbound {name}: {why} (run ")),
            "{err}"
        );
    }
}

/// The planned command of each check of [`LIST`], in `w`.
fn planned_commands(w: &World) -> Vec<String> {
    let checks = w.checks();
    let list = ListOfChecks::parse(LIST.as_bytes()).unwrap();
    let planner = Planner::new(SCRIPT, &checks, PROGRAM, None).unwrap();
    list.checks
        .iter()
        .map(|c| planner.command(c).unwrap())
        .collect()
}

/// Asserts that `make` in `w` signs every result unbound for `why`,
/// naming each check with it on `stderr` and counting it.
fn assert_every_result_unbound_for(w: &World, why: &worktree_matches::Unbound) {
    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_fresh_unbound_claims(&json(&receipt)["body"]["results"], &[true, false]);
    for name in ["fmt", "lint"] {
        assert!(
            err.contains(&format!("unbound {name}: {}; ", why.detail())),
            "{err}"
        );
    }
    assert_eq!(
        counted(&w.p, "result_receipt_unbound"),
        [
            format!("{} fmt", why.detail()),
            format!("{} lint", why.detail())
        ]
    );
}

#[test]
fn while_a_hook_observation_waits_outside_the_record_every_result_is_unbound() {
    let w = World::bound(TREE);
    hold_for_a_session_not_yet_found(&w);

    assert_every_result_unbound_for(&w, &worktree_matches::Unbound::ObservationPending);
}

#[test]
fn while_an_observation_held_beside_the_store_waits_every_result_is_unbound() {
    let w = World::bound(TREE);
    let dir = w.p.parinn_home().join("held-observations");
    crate::tests::owner_only_dirs(&dir);
    let private = |name: &str, text: &str| {
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        #[cfg(unix)]
        fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    };
    // Still being written: not yet waiting.
    private(".staged", "{");
    let (_, _, err) = w.make(&[]);
    assert!(!err.contains("unbound"), "{err}");
    // The store takes none of it.
    private(
        "0011223344556677",
        r#"{"hook":"SessionStart","harness_session":"s1","at":7}"#,
    );
    rusqlite::Connection::open(w.p.parinn_home().join("store.db"))
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON hook_observations \
             BEGIN SELECT RAISE(ABORT, 'refused'); END",
        )
        .unwrap();

    assert_every_result_unbound_for(&w, &worktree_matches::Unbound::ObservationPending);
}

#[test]
fn while_the_observations_held_beside_the_store_cannot_be_listed_every_result_is_unbound() {
    let w = World::bound(TREE);
    let taken = w.p.parinn_home().join("held-observations");
    fs::write(&taken, "").unwrap();
    #[cfg(unix)]
    fs::set_permissions(&taken, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();

    assert_every_result_unbound_for(&w, &worktree_matches::Unbound::ObservationPending);
}

#[test]
fn a_transcript_make_cannot_ingest_leaves_every_result_unbound() {
    let w = World::bound(TREE);
    let projects = w.p.dir.path().join(".claude").join("projects").join("p");
    fs::write(projects.join("bad.jsonl"), [0xff, 0xfe, b'\n']).unwrap();

    assert_every_result_unbound_for(&w, &worktree_matches::Unbound::NotIngested);
}

/// Holds in `w` a hook observation of a harness session whose transcript
/// no ingest has found yet, so none appends it.
fn hold_for_a_session_not_yet_found(w: &World) {
    let mut store = Store::open(&w.p.parinn_home().join("store.db")).unwrap();
    let observation = store::Observation {
        hook: "PreToolUse".to_owned(),
        harness_session: "u".to_owned(),
        transcript_path: "/w/u.jsonl".to_owned(),
        cwd: "/w/app".to_owned(),
        offset: None,
        source: None,
        prompt_id: None,
        attended: false,
        ancestry: None,
        harness: None,
        at: 0,
        worktree_match: None,
        hook_order: None,
        worktree_digest: None,
    };
    store.hold_observation(&observation, None).unwrap();
}

#[test]
fn a_refused_ingest_leaves_every_recorded_result_unbound() {
    let w = World::bound(TREE);
    w.p.configure("[unclosed");

    assert_every_result_unbound_for(&w, &worktree_matches::Unbound::NotIngested);
}

/// The refused ingest opened the store first, which made its schema.
#[test]
fn make_signs_when_its_ingest_is_refused_over_a_store_that_holds_no_schema() {
    let w = World::new();
    let home = w.p.parinn_home();
    for wal in ["store.db-wal", "store.db-shm"] {
        let _ = fs::remove_file(home.join(wal));
    }
    fs::write(home.join("store.db"), b"").unwrap();
    w.p.configure("[unclosed");

    let (code, receipt, err) = w.make(&[]);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(
        err.contains("parinn ingest: "),
        "its ingest is refused: {err}"
    );
    assert_eq!(json(&receipt)["body"]["results"], serde_json::json!([]));
}

#[test]
fn make_refuses_a_store_of_a_newer_schema() {
    let w = World::new();
    rusqlite::Connection::open(w.p.parinn_home().join("store.db"))
        .unwrap()
        .execute(
            "UPDATE meta SET value = '999' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();

    let (code, receipt, err) = w.make(&[]);

    assert_ne!(code, EXIT_OK, "{err}");
    assert_eq!(receipt, "", "no receipt is signed");
    assert!(err.contains("parinn result-receipt make: "), "{err}");
}

#[test]
fn make_refuses_a_store_of_an_older_schema_or_another_header_encoding_counted_once() {
    for (key, value) in [("schema_version", "0"), ("header_encoding", "other")] {
        let w = World::new();
        rusqlite::Connection::open(w.p.parinn_home().join("store.db"))
            .unwrap()
            .execute("UPDATE meta SET value = ?2 WHERE key = ?1", [key, value])
            .unwrap();

        let (code, receipt, err) = w.make(&[]);

        assert_ne!(code, EXIT_OK, "{key}: {err}");
        assert_eq!(receipt, "", "{key}: no receipt is signed");
        assert!(err.contains("parinn result-receipt make: "), "{err}");
        assert_eq!(counted(&w.p, "store_format_refused").len(), 1, "{key}");
    }
}

#[test]
fn each_part_of_the_record_make_could_not_read_is_audited_and_counted() {
    let w = World::new();
    let why = "a worktree match names no run or tool call";

    w.p.with_context(&DEV, |ctx| {
        report_left_out(
            ctx,
            &mut std::io::sink(),
            &Found {
                unread: vec![why, why],
                ..Found::default()
            },
        );
    });

    assert_eq!(counted(&w.p, "result_receipt_record_unread"), [why, why]);
}
