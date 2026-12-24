use record::commitment::commit;
use record::event::{EventKind, Provenance};
use serde_json::json;
use std::time::Duration;
use testkit::TempDir;

use super::*;

fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("store.db")).unwrap()
}

fn observed(hook: &str, session: &str, at: u64) -> Observation {
    Observation {
        hook: hook.to_owned(),
        harness_session: session.to_owned(),
        transcript_path: format!("/t/{session}.jsonl"),
        cwd: "/w".to_owned(),
        offset: Some(12),
        source: Some("startup".to_owned()),
        prompt_id: None,
        attended: false,
        ancestry: Some((1, false)),
        harness: Some(40),
        at,
        worktree_match: None,
        hook_order: None,
        worktree_digest: None,
    }
}

/// A tool call's hook observation of `session`, holding the worktree
/// match `found` on `side` of the call `toolu_1`.
fn matched(
    hook: &str,
    harness_session: &str,
    side: Side,
    found: WorktreeMatchState,
) -> Observation {
    let decided = found != WorktreeMatchState::Unknown;
    Observation {
        hook: hook.to_owned(),
        harness_session: harness_session.to_owned(),
        transcript_path: String::new(),
        cwd: String::new(),
        offset: Some(30),
        source: None,
        prompt_id: None,
        attended: false,
        ancestry: None,
        harness: None,
        at: 7,
        hook_order: None,
        worktree_digest: None,
        worktree_match: Some(WorktreeMatch {
            tool_use_id: "toolu_1".to_owned(),
            side,
            commit_id: decided.then(|| "a".repeat(40)),
            tree_id: decided.then(|| "b".repeat(40)),
            state: found,
            agent_id: None,
        }),
    }
}

/// `o` as the store reads it back once held `n`th among the
/// observations that keep a hook order (REC-28).
fn ordered(o: &Observation, n: u64) -> Observation {
    Observation {
        hook_order: Some(n),
        ..o.clone()
    }
}

/// Whether the store has made its table of worktree matches.
fn has_matches_table(store: &Store) -> bool {
    store
        .conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'worktree_matches'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn a_worktree_match_reads_back_with_the_hook_observation_that_holds_it() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let start = observed("SessionStart", "s1", 1);
    let before = matched(
        "PreToolUse",
        "s1",
        Side::Before,
        WorktreeMatchState::Matches,
    );
    let after = matched(
        "PostToolUse",
        "s1",
        Side::After,
        WorktreeMatchState::Unknown,
    );
    let differs = matched(
        "PostToolUse",
        "s1",
        Side::After,
        WorktreeMatchState::Differs,
    );

    let ids: Vec<i64> = [&start, &before, &after, &differs]
        .into_iter()
        .map(|o| store.hold_observation(o, None).unwrap().0)
        .collect();

    let held: Vec<(i64, Observation)> = store
        .hook_observations()
        .unwrap()
        .into_iter()
        .map(|h| (h.id, h.observation))
        .collect();
    assert_eq!(
        held,
        [
            (ids[0], ordered(&start, 1)),
            (ids[1], ordered(&before, 2)),
            (ids[2], ordered(&after, 3)),
            (ids[3], ordered(&differs, 4))
        ]
    );
}

#[test]
fn a_store_made_before_worktree_matches_makes_their_table_as_it_holds_one() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store
        .hold_observation(&observed("SessionStart", "s1", 1), None)
        .unwrap();
    assert!(!has_matches_table(&store), "no table until a match is held");
    assert_eq!(store.hook_observations().unwrap().len(), 1);
    let path = dir.path().join("store.db");
    let read_only = Store::open_read_only(&path).unwrap();
    assert_eq!(read_only.hook_observations().unwrap().len(), 1);
    drop(read_only);

    let before = matched(
        "PreToolUse",
        "s1",
        Side::Before,
        WorktreeMatchState::Matches,
    );
    store.hold_observation(&before, None).unwrap();
    store.hold_observation(&before, None).unwrap();

    assert!(has_matches_table(&store));
    assert_eq!(
        store.foreign_schema_objects().unwrap(),
        Vec::<String>::new()
    );
    let read_only = Store::open_read_only(&path).unwrap();
    let held = read_only.hook_observations().unwrap();
    assert_eq!(held.len(), 3);
    assert_eq!(held[1].observation, ordered(&before, 2));
    assert_eq!(held[2].observation, ordered(&before, 3));
}

/// Whether the store has made its table of hook observations' REC-27
/// and REC-28 fields.
fn has_fields_table(store: &Store) -> bool {
    store
        .conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'hook_observation_fields'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn a_subagents_worktree_match_reads_back_with_its_agent_id() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let main = matched(
        "PreToolUse",
        "s1",
        Side::Before,
        WorktreeMatchState::Matches,
    );
    let prompt = Observation {
        prompt_id: Some("p1".to_owned()),
        ..observed("UserPromptSubmit", "s1", 2)
    };
    store.hold_observation(&prompt, None).unwrap();
    assert!(!has_fields_table(&store), "no table until a field is held");
    store.hold_observation(&main, None).unwrap();
    let mut subagent = main.clone();
    if let Some(m) = subagent.worktree_match.as_mut() {
        m.agent_id = Some("a666d62ff58fed26d".to_owned());
    }

    store.hold_observation(&subagent, None).unwrap();

    assert!(has_fields_table(&store));
    assert_eq!(
        store.foreign_schema_objects().unwrap(),
        Vec::<String>::new()
    );
    let path = dir.path().join("store.db");
    let held: Vec<Observation> = Store::open_read_only(&path)
        .unwrap()
        .hook_observations()
        .unwrap()
        .into_iter()
        .map(|h| h.observation)
        .collect();
    assert_eq!(held, [prompt, ordered(&main, 1), ordered(&subagent, 2)]);
}

#[test]
fn start_and_end_observations_and_worktree_matches_take_an_increasing_hook_order() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("store.db");
    let mut store = open(&dir);
    let prompt = Observation {
        prompt_id: Some("p1".to_owned()),
        ..observed("UserPromptSubmit", "s1", 2)
    };
    let before = matched(
        "PreToolUse",
        "s1",
        Side::Before,
        WorktreeMatchState::Matches,
    );
    for o in [
        &observed("SessionStart", "s1", 1),
        &prompt,
        &before,
        &observed("SessionEnd", "s1", 3),
    ] {
        store.hold_observation(o, None).unwrap();
    }
    drop(store);
    let mut store = Store::open(&path).unwrap();
    store
        .hold_observation(&observed("SessionStart", "s2", 4), None)
        .unwrap();

    let orders: Vec<(String, Option<u64>)> = store
        .hook_observations()
        .unwrap()
        .into_iter()
        .map(|h| (h.observation.hook, h.observation.hook_order))
        .collect();
    assert_eq!(
        orders,
        [
            ("SessionStart".to_owned(), Some(1)),
            ("UserPromptSubmit".to_owned(), None),
            ("PreToolUse".to_owned(), Some(2)),
            ("SessionEnd".to_owned(), Some(3)),
            ("SessionStart".to_owned(), Some(4)),
        ]
    );
    assert_eq!(
        store.foreign_schema_objects().unwrap(),
        Vec::<String>::new()
    );
}

#[test]
fn a_start_observation_and_a_worktree_match_read_back_with_their_worktree_digest() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let digest = WorktreeDigest {
        digest: "d".repeat(64),
        key: "f".repeat(64),
    };
    let start = Observation {
        worktree_digest: Some(digest.clone()),
        ..observed("SessionStart", "s1", 1)
    };
    let before = Observation {
        worktree_digest: Some(digest),
        ..matched(
            "PreToolUse",
            "s1",
            Side::Before,
            WorktreeMatchState::Matches,
        )
    };
    store.hold_observation(&start, None).unwrap();
    store.hold_observation(&before, None).unwrap();

    let held: Vec<Observation> = store
        .hook_observations()
        .unwrap()
        .into_iter()
        .map(|h| h.observation)
        .collect();
    assert_eq!(held, [ordered(&start, 1), ordered(&before, 2)]);
}

#[test]
fn a_hook_order_is_never_reused_once_its_observations_fields_are_gone() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store
        .hold_observation(&observed("SessionStart", "s1", 1), None)
        .unwrap();
    store
        .conn
        .execute_batch("DELETE FROM hook_observation_fields")
        .unwrap();

    store
        .hold_observation(&observed("SessionEnd", "s1", 2), None)
        .unwrap();

    let last = store.hook_observations().unwrap().pop().unwrap();
    assert_eq!(last.observation.hook_order, Some(2));
}

#[test]
fn a_side_and_a_state_name_themselves_and_read_back() {
    for side in [Side::Before, Side::After] {
        assert_eq!(Side::parse(side.as_str()), Some(side));
    }
    assert_eq!(
        (Side::Before.as_str(), Side::After.as_str()),
        ("before", "after")
    );
    for state in [
        WorktreeMatchState::Matches,
        WorktreeMatchState::Differs,
        WorktreeMatchState::Unknown,
    ] {
        assert_eq!(WorktreeMatchState::parse(state.as_str()), Some(state));
    }
    assert_eq!(
        [
            WorktreeMatchState::Matches.as_str(),
            WorktreeMatchState::Differs.as_str(),
            WorktreeMatchState::Unknown.as_str()
        ],
        ["matches", "differs", "unknown"]
    );
    assert_eq!(Side::parse("during"), None);
    assert_eq!(WorktreeMatchState::parse("Matches"), None);
}

#[test]
fn a_worktree_match_whose_side_or_state_does_not_parse_is_corrupt() {
    for (column, value) in [("side", "during"), ("state", "maybe")] {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir);
        let before = matched(
            "PreToolUse",
            "s1",
            Side::Before,
            WorktreeMatchState::Matches,
        );
        store.hold_observation(&before, None).unwrap();
        store
            .conn
            .execute(
                &format!("UPDATE worktree_matches SET {column} = ?1"),
                [value],
            )
            .unwrap();

        let read = store.hook_observations();

        assert!(
            matches!(&read, Err(StoreError::Corrupt { what, .. }) if what.contains(value)),
            "{read:?}"
        );
    }
}

#[test]
fn a_harness_sessions_binding_is_its_latest_session_start_an_mcp_server_took() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let first = observed("SessionStart", "s1", 1);
    let mut second = observed("SessionStart", "s1", 2);
    second.cwd = "/w/second".to_owned();
    second.harness = Some(41);
    let mut other = observed("SessionStart", "s2", 3);
    other.cwd = "/w/other".to_owned();
    for o in [&first, &second, &other] {
        store.hold_observation(o, None).unwrap();
    }
    assert_eq!(store.taken_session_start("s1").unwrap(), None, "none taken");

    store.take_bindings(40).unwrap();
    let bound = store.taken_session_start("s1").unwrap().unwrap();
    assert_eq!(bound.observation.cwd, "/w");
    assert!(bound.taken);

    store.take_bindings(41).unwrap();
    let bound = store.taken_session_start("s1").unwrap().unwrap();
    assert_eq!(bound.observation.cwd, "/w/second", "the latest taken");
    assert_eq!(
        store
            .taken_session_start("s2")
            .unwrap()
            .unwrap()
            .observation
            .cwd,
        "/w/other"
    );
    assert_eq!(store.taken_session_start("s3").unwrap(), None);
    assert_eq!(store.taken_session_start("' OR 1=1 --").unwrap(), None);
}

/// PRV-08: a rollback journal on disk would hold the keys.
#[test]
fn a_copy_s_prompt_commitments_are_erased_with_no_journal_on_disk() {
    let dir = TempDir::new().unwrap();
    let copy = Connection::open(dir.path().join("copy.db")).unwrap();
    copy.execute_batch(SCHEMA).unwrap();
    copy.execute_batch("INSERT INTO prompt_commitments VALUES ('s', 'p', 'k', 'c', 0)")
        .unwrap();

    erase_prompt_commitments(&copy).unwrap();

    let left: i64 = copy
        .query_row("SELECT count(*) FROM prompt_commitments", [], |r| r.get(0))
        .unwrap();
    let journal: String = copy
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!((left, journal.as_str()), (0, "memory"));
}

fn committed(session: &str, prompt_id: &str, text: &str) -> PromptCommitment {
    let key = CommitmentKey::from_bytes([7; 32]);
    PromptCommitment {
        harness_session: session.to_owned(),
        prompt_id: prompt_id.to_owned(),
        commitment: commit(&key, &json!(text)).unwrap(),
        key,
        used: false,
    }
}

#[test]
fn a_held_observation_reads_back_with_its_fields_not_appended() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let start = observed("SessionStart", "s1", 100);
    let mut prompt = observed("UserPromptSubmit", "s1", 101);
    prompt.prompt_id = Some("p1".into());
    prompt.attended = true;
    prompt.ancestry = None;
    prompt.offset = None;
    prompt.source = None;

    let first = store.hold_observation(&start, None).unwrap().0;
    let second = store
        .hold_observation(&prompt, Some(&committed("s1", "p1", "hi")))
        .unwrap()
        .0;

    let held = store.hook_observations().unwrap();
    assert_eq!(
        held,
        [
            Held {
                id: first,
                observation: ordered(&start, 1),
                appended: false,
                taken: false,
            },
            Held {
                id: second,
                observation: prompt,
                appended: false,
                taken: false,
            }
        ]
    );
}

#[test]
fn a_prompt_commitment_is_kept_once_and_used_up_with_the_events_it_names() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let mut prompt = observed("UserPromptSubmit", "s1", 1);
    prompt.prompt_id = Some("p1".into());
    let id = store
        .hold_observation(&prompt, Some(&committed("s1", "p1", "first")))
        .unwrap()
        .0;
    store
        .hold_observation(&prompt, Some(&committed("s1", "p1", "second")))
        .unwrap();
    assert_eq!(
        store.prompt_commitment("s1", "p1").unwrap(),
        Some(PromptState::Held(committed("s1", "p1", "first")))
    );
    assert_eq!(store.prompt_commitment("s1", "p2").unwrap(), None);

    let writer = WriterId::derive(&[1; 32]);
    let event = NewEvent {
        kind: EventKind::HookObservation,
        provenance: Provenance::Structural,
        content: json!({"hook": "UserPromptSubmit"}),
        commitment_key: CommitmentKey::from_bytes([2; 32]),
        transcript_timestamp: None,
    };
    let appended = store
        .append_observed(writer, &[], &[(event, id)], &[("s1".into(), "p1".into())])
        .unwrap();

    assert_eq!(appended.len(), 1);
    assert_eq!(store.log(writer).unwrap().len(), 1);
    let held = store.hook_observations().unwrap();
    assert_eq!(
        held.iter().map(|h| h.appended).collect::<Vec<_>>(),
        [true, false]
    );
    assert_eq!(
        store.prompt_commitment("s1", "p1").unwrap(),
        Some(PromptState::Held(PromptCommitment {
            used: true,
            ..committed("s1", "p1", "first")
        }))
    );
    let addressed: bool = store
        .conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'worktree_match_addresses'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        !addressed,
        "a store with no worktree match keeps no address"
    );
    assert_eq!(
        store.append_observed(writer, &[], &[], &[]).unwrap(),
        Vec::new()
    );
}

#[test]
fn an_untaken_session_binding_is_counted_by_one_reader_only() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let old = store
        .hold_observation(&observed("SessionStart", "s1", 10), None)
        .unwrap()
        .0;
    store
        .hold_observation(&observed("SessionStart", "s2", 50), None)
        .unwrap();
    store
        .hold_observation(&observed("UserPromptSubmit", "s1", 5), None)
        .unwrap();

    let untaken = store.untaken_bindings(41).unwrap();
    assert_eq!(untaken.iter().map(|h| h.id).collect::<Vec<_>>(), [old]);
    assert!(store.count_binding(old).unwrap());
    assert!(!store.count_binding(old).unwrap());
    assert_eq!(store.untaken_bindings(41).unwrap(), Vec::new());
}

#[test]
fn an_mcp_server_takes_its_own_harness_processs_bindings_once_and_none_is_counted_untaken() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let own = store
        .hold_observation(&observed("SessionStart", "s1", 10), None)
        .unwrap()
        .0;
    let mut other = observed("SessionStart", "s2", 10);
    other.harness = Some(41);
    store.hold_observation(&other, None).unwrap();
    let mut unread = observed("SessionStart", "s3", 10);
    unread.harness = None;
    store.hold_observation(&unread, None).unwrap();
    let mut prompt = observed("UserPromptSubmit", "s1", 10);
    prompt.prompt_id = Some("p1".into());
    store.hold_observation(&prompt, None).unwrap();

    let taken = store.take_bindings(40).unwrap();

    assert_eq!(taken.iter().map(|h| h.id).collect::<Vec<_>>(), [own]);
    assert!(taken[0].taken);
    assert_eq!(store.take_bindings(40).unwrap(), Vec::new());
    let untaken: Vec<String> = store
        .untaken_bindings(100)
        .unwrap()
        .into_iter()
        .map(|h| h.observation.harness_session)
        .collect();
    assert_eq!(untaken, ["s2", "s3"]);
    assert!(
        store
            .hook_observations()
            .unwrap()
            .iter()
            .any(|h| h.id == own && h.taken)
    );
}

#[test]
fn a_prompt_commitment_whose_key_does_not_parse_is_corrupt() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store
        .hold_observation(
            &observed("UserPromptSubmit", "s1", 1),
            Some(&committed("s1", "p1", "x")),
        )
        .unwrap();
    store
        .conn
        .execute("UPDATE prompt_commitments SET commitment_key = 'zz'", [])
        .unwrap();
    assert!(matches!(
        store.prompt_commitment("s1", "p1"),
        Err(StoreError::Corrupt { .. })
    ));
    store
        .conn
        .execute(
            &format!(
                "UPDATE prompt_commitments SET commitment_key = '{}', commitment = 'zz'",
                CommitmentKey::from_bytes([7; 32]).to_hex()
            ),
            [],
        )
        .unwrap();
    assert!(matches!(
        store.prompt_commitment("s1", "p1"),
        Err(StoreError::Corrupt { .. })
    ));
}

#[test]
fn counts_and_offsets_stay_within_what_sqlite_holds() {
    assert_eq!(count(-1), 0);
    assert_eq!(count(5), 5);
    assert_eq!(sql_count(u64::MAX), i64::MAX);
}

#[test]
fn holding_and_counting_fail_when_sqlite_does() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let id = store
        .hold_observation(&observed("SessionStart", "s1", 1), None)
        .unwrap()
        .0;
    store
        .conn
        .execute_batch("DROP TABLE hook_observations")
        .unwrap();

    assert!(matches!(
        store.hold_observation(&observed("SessionStart", "s2", 2), None),
        Err(StoreError::Sqlite(_))
    ));
    assert!(matches!(
        store.count_binding(id),
        Err(StoreError::Sqlite(_))
    ));
    assert!(matches!(
        store.taken_session_start("s1"),
        Err(StoreError::Sqlite(_))
    ));
}

#[test]
fn holding_a_worktree_match_fails_whole_when_sqlite_does() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let before = matched(
        "PreToolUse",
        "s1",
        Side::Before,
        WorktreeMatchState::Matches,
    );
    store.hold_observation(&before, None).unwrap();
    store
        .conn
        .execute_batch("DROP TABLE worktree_matches; CREATE VIEW worktree_matches AS SELECT 1")
        .unwrap();

    assert!(matches!(
        store.hold_observation(&before, None),
        Err(StoreError::Sqlite(_))
    ));
    assert_eq!(
        store
            .conn
            .query_row("SELECT count(*) FROM hook_observations", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1,
        "nothing held"
    );
}

#[test]
fn session_bindings_are_counted_taken_and_untaken_and_a_prompt_is_neither() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    assert_eq!(store.binding_counts().unwrap(), (0, 0));
    store
        .hold_observation(&observed("SessionStart", "s1", 10), None)
        .unwrap();
    let mut other = observed("SessionStart", "s2", 10);
    other.harness = Some(41);
    store.hold_observation(&other, None).unwrap();
    let mut prompt = observed("UserPromptSubmit", "s1", 10);
    prompt.prompt_id = Some("p1".into());
    store.hold_observation(&prompt, None).unwrap();
    assert_eq!(store.binding_counts().unwrap(), (0, 2));

    store.take_bindings(40).unwrap();

    assert_eq!(store.binding_counts().unwrap(), (1, 1));
}

#[test]
fn a_pending_hook_observation_is_found_until_every_one_is_appended() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    assert!(!store.has_pending_observation().unwrap(), "none held");

    let o = observed("SessionStart", "s1", 1);
    let id = store.hold_observation(&o, None).unwrap().0;
    assert!(store.has_pending_observation().unwrap());

    store
        .conn
        .execute(
            "UPDATE hook_observations SET appended = 1 WHERE id = ?1",
            [id],
        )
        .unwrap();
    assert!(
        !store.has_pending_observation().unwrap(),
        "every one appended"
    );
}

#[test]
fn a_pending_hook_observation_that_cannot_be_read_fails() {
    let dir = TempDir::new().unwrap();
    let store = open(&dir);
    store
        .conn
        .execute_batch("DROP TABLE hook_observations")
        .unwrap();

    assert!(store.has_pending_observation().is_err());
}

#[test]
fn fields_the_store_refuses_to_hold_fail_the_observation_s_hold() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store
        .conn
        .execute_batch(&format!(
            "{}CREATE TRIGGER refuse BEFORE INSERT ON hook_observation_fields \
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            super::OBSERVATION_FIELDS
        ))
        .unwrap();

    let held = store.hold_observation(&observed("SessionStart", "s1", 1), None);

    assert!(held.is_err());
    assert!(
        store.hook_observations().unwrap().is_empty(),
        "nothing held"
    );
}

#[test]
fn an_observation_whose_hook_order_cannot_be_taken_is_held_with_none() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store
        .hold_observation(&observed("SessionStart", "s1", 1), None)
        .unwrap();
    let refuse = "CREATE TRIGGER refuse BEFORE UPDATE ON hook_orders \
                  BEGIN SELECT RAISE(ABORT, 'refused'); END";
    store.conn.execute_batch(refuse).unwrap();

    let (_, unordered) = store
        .hold_observation(&observed("SessionEnd", "s1", 2), None)
        .unwrap();
    store.conn.execute_batch("DROP TRIGGER refuse").unwrap();
    store
        .hold_observation(&observed("SessionEnd", "s1", 3), None)
        .unwrap();

    assert!(unordered.is_some(), "the cause is given back");
    let orders: Vec<Option<u64>> = store
        .hook_observations()
        .unwrap()
        .into_iter()
        .map(|h| h.observation.hook_order)
        .collect();
    assert_eq!(orders, [Some(1), None, Some(2)]);
}

#[test]
fn an_observation_held_unordered_takes_no_hook_order() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);

    store
        .hold_unordered(&observed("SessionEnd", "s1", 1))
        .unwrap();

    assert_eq!(
        store.hook_observations().unwrap()[0].observation.hook_order,
        None
    );
}

#[test]
fn a_write_past_its_wait_on_another_processs_lock_fails_as_busy() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    let other = Connection::open(dir.path().join("store.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    store.wait_at_most(Duration::ZERO).unwrap();

    let failed = store
        .hold_observation(&observed("SessionEnd", "s1", 1), None)
        .unwrap_err();

    assert!(failed.is_busy(), "{failed}");
    assert!(!StoreError::Full(WriterId::derive(&[1; 32])).is_busy());
}
