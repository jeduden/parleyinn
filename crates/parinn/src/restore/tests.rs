use serde_json::Value;

use administration::home::Home;

use std::error::Error;

use super::*;

#[test]
fn the_answer_is_the_harness_s_session_start_output_carrying_the_block() {
    let room = record::id::RoomId::derive(&[1; 32], &[0; 16]);
    let pin = administration::pin::Pin {
        seq: record::id::Seq::new(1).unwrap(),
        room: room.to_string(),
        pin_type: "constraint".to_owned(),
        priority: 1,
        text: "b".to_owned(),
    };
    let budget = PinBudget {
        personal_room: room,
        writer: record::id::WriterId::derive(&[2; 32]),
        max_model_tokens: 1_000,
    };
    let block = block(&pin_lines(&[pin], &budget).lines, &[]);
    let answer: Value = serde_json::from_str(&answer(At::Compaction, &block)).unwrap();

    assert_eq!(
        answer["hookSpecificOutput"]["hookEventName"],
        "SessionStart"
    );
    assert_eq!(
        answer["hookSpecificOutput"]["additionalContext"],
        block.as_str()
    );
}

#[test]
fn a_record_that_does_not_read_gives_no_block_and_is_audited_and_counted() {
    let dir = testkit::TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();

    // A store that holds no node.
    drop(Store::open(&home.store()).unwrap());

    assert_eq!(of(&home, &sources(dir.path()), At::Compaction, 7), "");

    let entries = Log::new(home.audit()).entries().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].counter.as_deref(), Some("restore_failed"));
    assert_eq!(entries[0].operation, "hook SessionStart");
    assert_eq!(entries[0].detail, "node not found");
}

/// Settings layers under `dir`, where no file is yet.
fn sources(dir: &std::path::Path) -> configuration::Sources {
    configuration::Sources {
        configuration: dir.join("config.toml"),
        repository: None,
        managed: dir.join("managed.toml"),
        running: configuration::source::OsUser::Known(0),
    }
}

fn noted(built: Result<Built, RestoreError>) -> (String, Vec<Note>) {
    let seen = std::cell::RefCell::new(Vec::new());
    let answer = report(built, &|note| seen.borrow_mut().push(note));

    (answer, seen.into_inner())
}

#[test]
fn each_pin_left_out_is_noted_and_the_answer_is_kept() {
    let built = Built {
        answer: "a".to_owned(),
        refused: 2,
        omitted: 0,
    };
    let (answer, seen) = noted(Ok(built));

    assert_eq!(answer, "a");
    assert_eq!(seen.len(), 2);
    assert!(seen.iter().all(|n| *n == Note::Refused));
}

#[test]
fn a_block_with_nothing_refused_notes_nothing_and_a_failure_is_noted_once() {
    let clean = Built {
        answer: "a".to_owned(),
        refused: 0,
        omitted: 0,
    };

    assert_eq!(noted(Ok(clean)), ("a".to_owned(), Vec::new()));
    assert_eq!(
        noted(Err(RestoreError::Store(StoreError::Permissions {
            mode: 0o644
        }))),
        (String::new(), vec![Note::Failed("store not read")])
    );
}

#[test]
fn each_failure_keeps_its_cause_and_has_fixed_words_of_its_own() {
    let store = RestoreError::Store(StoreError::Permissions { mode: 0o644 });
    let node = RestoreError::Node(AdminError::NoHome);
    let acts = RestoreError::Acts(AdminError::NoHome);

    assert_eq!(store.detail(), "store not read");
    assert_eq!(node.detail(), "node not found");
    assert_eq!(acts.detail(), "acts not read");
    for error in [&store, &node, &acts] {
        assert!(error.source().is_some());
        assert!(error.to_string().starts_with(error.detail()));
    }
}

#[test]
fn a_start_in_a_home_with_no_node_returns_nothing_and_notes_nothing() {
    let dir = testkit::TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();

    for at in [At::Start, At::Prompt] {
        assert_eq!(of(&home, &sources(dir.path()), at, 7), "");
    }

    assert!(Log::new(home.audit()).entries().unwrap().is_empty());
}

#[test]
fn a_restore_that_fails_on_a_prompt_is_audited_under_the_prompt_s_hook() {
    let dir = testkit::TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();
    // A node, whose store no longer opens.
    Node::open(
        &home,
        &mut Store::open(&home.store()).unwrap(),
        &mut key::random::OsEntropy,
    )
    .unwrap();
    std::fs::remove_file(home.store()).unwrap();
    crate::tests::owner_only_dirs(&home.store());

    assert_eq!(of(&home, &sources(dir.path()), At::Prompt, 7), "");

    let entries = Log::new(home.audit()).entries().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].operation, "hook UserPromptSubmit");
    assert_eq!(entries[0].detail, "store not read");
}

#[test]
fn pins_omitted_over_the_budget_are_noted_once_with_their_count() {
    let built = Built {
        answer: "a".to_owned(),
        refused: 0,
        omitted: 3,
    };
    let seen = std::cell::RefCell::new(Vec::new());

    let answer = report(Ok(built), &|note| seen.borrow_mut().push(note));

    assert_eq!(answer, "a");
    assert_eq!(seen.into_inner(), [Note::Omitted(3)]);
}

#[test]
fn the_pin_budget_is_the_setting_in_force() {
    let dir = testkit::TempDir::new().unwrap();
    let mut sources = sources(dir.path());
    assert_eq!(pin_budget(&sources, &[]), 1_000);

    sources.configuration = dir.path().join("lower.toml");
    std::fs::write(
        &sources.configuration,
        "[pin_budget]\nmax_model_tokens = 7000\n",
    )
    .unwrap();
    let owner_only = std::os::unix::fs::PermissionsExt::from_mode(0o600);
    std::fs::set_permissions(&sources.configuration, owner_only).unwrap();
    let meta = std::fs::metadata(&sources.configuration).unwrap();
    let uid = std::os::unix::fs::MetadataExt::uid(&meta);
    sources.running = configuration::source::OsUser::Known(uid);
    assert_eq!(pin_budget(&sources, &[]), 7_000);

    // Lowering it awaits the principal's acceptance (ADM-04).
    std::fs::write(
        &sources.configuration,
        "[pin_budget]\nmax_model_tokens = 7\n",
    )
    .unwrap();
    assert_eq!(pin_budget(&sources, &[]), 1_000);
}

#[test]
fn a_refused_pin_is_counted_as_rejected() {
    assert_eq!(
        Note::Refused.occurrence("hook SessionStart"),
        Occurrence::Degraded {
            kind: Kind::Rejected,
            counter: Counter::RestorePinRefused,
            operation: "hook SessionStart",
            detail: "pin text no longer passes the pin bounds",
        }
    );
}

#[test]
fn a_setting_that_is_no_count_gives_no_tokens() {
    assert_eq!(tokens(Some(&configuration::Value::Integer(7))), 7);
    assert_eq!(tokens(Some(&configuration::Value::Bool(true))), 0);
    assert_eq!(tokens(None), 0);
}
