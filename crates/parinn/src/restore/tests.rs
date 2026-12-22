use serde_json::Value;

use administration::home::Home;

use std::error::Error;

use super::*;

#[test]
fn the_answer_is_the_harness_s_session_start_output_carrying_the_block() {
    let pin = administration::pin::Pin {
        earlier: Vec::new(),
        current: record::id::Seq::new(1).unwrap(),
        seq: record::id::Seq::new(1).unwrap(),
        room: "r".to_owned(),
        pin_type: "constraint".to_owned(),
        priority: 1,
        text: "b".to_owned(),
    };
    let block = block(&pin_lines(&[pin]).lines);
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

    assert_eq!(of(&home, At::Compaction, 7), "");

    let entries = Log::new(home.audit()).entries().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].counter.as_deref(), Some("restore_failed"));
    assert_eq!(entries[0].operation, "hook SessionStart");
    assert_eq!(entries[0].detail, "node not found");
}

fn noted(built: Result<Built, RestoreError>) -> (String, Vec<(Counter, Kind, &'static str)>) {
    let seen = std::cell::RefCell::new(Vec::new());
    let answer = report(built, &|counter, kind, detail| {
        seen.borrow_mut().push((counter, kind, detail));
    });

    (answer, seen.into_inner())
}

#[test]
fn each_pin_left_out_is_noted_and_the_answer_is_kept() {
    let built = Built {
        answer: "a".to_owned(),
        refused: 2,
    };
    let (answer, seen) = noted(Ok(built));

    assert_eq!(answer, "a");
    assert_eq!(seen.len(), 2);
    assert!(
        seen.iter()
            .all(|(c, k, _)| *c == Counter::RestorePinRefused && *k == Kind::Rejected)
    );
}

#[test]
fn a_block_with_nothing_refused_notes_nothing_and_a_failure_is_noted_once() {
    let clean = Built {
        answer: "a".to_owned(),
        refused: 0,
    };

    assert_eq!(noted(Ok(clean)), ("a".to_owned(), Vec::new()));
    assert_eq!(
        noted(Err(RestoreError::Store(StoreError::Permissions {
            mode: 0o644
        }))),
        (
            String::new(),
            vec![(Counter::RestoreFailed, Kind::Failed, "store not read")]
        )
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
        assert_eq!(of(&home, at, 7), "");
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

    assert_eq!(of(&home, At::Prompt, 7), "");

    let entries = Log::new(home.audit()).entries().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].operation, "hook UserPromptSubmit");
    assert_eq!(entries[0].detail, "store not read");
}

/// What `emit` wrote and what it asked the audit log to take, the log
/// answering as `takes` does.
fn emitted(
    hook: Hook,
    stdout: &mut dyn std::io::Write,
    takes: impl Fn(&Occurrence) -> bool,
) -> Vec<(Option<Counter>, &'static str)> {
    answered(hook, "block", stdout, takes)
}

/// [`emitted`], for the answer `out`.
fn answered(
    hook: Hook,
    out: &str,
    stdout: &mut dyn std::io::Write,
    takes: impl Fn(&Occurrence) -> bool,
) -> Vec<(Option<Counter>, &'static str)> {
    let asked = std::cell::RefCell::new(Vec::new());
    emit(hook, out, stdout, &|occurrence| {
        asked.borrow_mut().push(match *occurrence {
            Occurrence::Degraded {
                counter, detail, ..
            } => (Some(counter), detail),
            Occurrence::Injected { detail, .. } => (None, detail),
            _ => (None, "another entry"),
        });
        takes(occurrence)
    });

    asked.into_inner()
}

const INJECTION: (Option<Counter>, &str) = (None, "UserPromptSubmit injection");
const HELD_BACK: (Option<Counter>, &str) = (
    Some(Counter::RestoreFailed),
    "restore block held back: its injection was not audited",
);

#[test]
fn a_prompt_s_block_is_written_once_its_injection_is_audited() {
    let mut out = Vec::new();

    let asked = emitted(Hook::UserPromptSubmit, &mut out, |_| true);

    assert_eq!(out, b"block");
    assert_eq!(asked, [INJECTION]);
}

#[test]
fn a_session_start_s_block_is_written_with_nothing_audited() {
    let mut out = Vec::new();

    let asked = emitted(Hook::SessionStart, &mut out, |_| true);

    assert_eq!(out, b"block");
    assert_eq!(asked, []);
}

#[test]
fn a_block_held_back_is_counted_whether_the_audit_refuses_or_panics() {
    let refused = |o: &Occurrence| !matches!(o, Occurrence::Injected { .. });
    let panics = |o: &Occurrence| match o {
        Occurrence::Injected { .. } => panic!("audit"),
        _ => true,
    };

    let mut out = Vec::new();
    let asked = emitted(Hook::UserPromptSubmit, &mut out, refused);
    assert_eq!(
        (out.as_slice(), asked),
        (&b""[..], vec![INJECTION, HELD_BACK])
    );

    let asked = emitted(Hook::UserPromptSubmit, &mut out, panics);
    assert_eq!(
        (out.as_slice(), asked),
        (&b""[..], vec![INJECTION, HELD_BACK])
    );
}

#[test]
fn a_block_that_cannot_be_written_is_counted() {
    // A slice with no room takes no byte.
    let mut full: &mut [u8] = &mut [];

    let asked = emitted(Hook::UserPromptSubmit, &mut full, |_| true);

    assert_eq!(
        asked,
        [
            INJECTION,
            (
                Some(Counter::RestoreFailed),
                "restore block could not be written"
            )
        ]
    );
}

#[test]
fn a_node_with_nothing_to_restore_gets_the_hint_after_a_compaction_and_no_block_at_a_start() {
    let dir = testkit::TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut key::random::OsEntropy).unwrap();

    assert_eq!(build(&store, &node, At::Start).unwrap().answer, "");
    assert_eq!(
        build(&store, &node, At::Compaction).unwrap().answer,
        answer(At::Compaction, &block(&[]))
    );
}

#[test]
fn a_prompt_with_no_block_is_neither_audited_nor_counted() {
    let mut out = Vec::new();

    let asked = answered(Hook::UserPromptSubmit, "", &mut out, |_| false);

    assert_eq!((out.as_slice(), asked), (&b""[..], Vec::new()));
}

#[test]
fn a_block_holds_the_hint_only_with_history_and_is_none_with_neither() {
    let pin = administration::pin::Pin {
        earlier: Vec::new(),
        current: record::id::Seq::new(1).unwrap(),
        seq: record::id::Seq::new(1).unwrap(),
        room: "r".to_owned(),
        pin_type: "constraint".to_owned(),
        priority: 1,
        text: "b".to_owned(),
    };
    let lines = pin_lines(&[pin]).lines;

    assert_eq!(block_of(&lines, true), Some(block(&lines)));
    assert_eq!(block_of(&lines, false), Some(pins_block(&lines)));
    assert_eq!(block_of(&[], true), Some(block(&[])));
    assert_eq!(block_of(&[], false), None);
}

#[test]
fn only_a_run_seat_of_the_personal_room_is_history_and_only_once_it_holds_an_event() {
    let dir = testkit::TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let mut entropy = key::random::OsEntropy;
    let node = Node::open(&home, &mut store, &mut entropy).unwrap();
    let run = node
        .certify_ingest_seat(&home, &mut store, &mut entropy)
        .unwrap();
    let room = node.personal_room();
    let device = store
        .seats()
        .unwrap()
        .into_iter()
        .find(|s| s.writer == node.device_writer())
        .unwrap();
    let elsewhere = StoredSeat {
        room: RoomId::derive(&[0; 32], &[0; 16]),
        ..run.clone()
    };

    assert!(counts_as_history(&run, room));
    assert!(!counts_as_history(&device, room));
    assert!(!counts_as_history(&elsewhere, room));
    // The run seat holds no event yet.
    assert!(!has_history(&store, &node).unwrap());
}

#[test]
fn each_hook_and_source_has_its_restore_point_or_none() {
    let start = |source| at_of(Hook::SessionStart, source, false);

    assert_eq!(start(Some("compact")), Some(At::Compaction));
    for source in ["startup", "resume", "clear", "fork"] {
        assert_eq!(start(Some(source)), Some(At::Start), "{source}");
    }
    assert_eq!(start(Some("other")), None);
    assert_eq!(start(None), None);
    assert_eq!(at_of(Hook::UserPromptSubmit, None, true), Some(At::Prompt));
    assert_eq!(at_of(Hook::UserPromptSubmit, None, false), None);
    assert_eq!(at_of(Hook::SessionEnd, Some("startup"), true), None);
}

#[test]
fn a_restore_block_carries_a_pin_s_current_version_and_no_unpinned_pin() {
    let p = crate::tests::Process::new();
    let dev = crate::tests::DEV;
    let add = |text: &str| {
        let (_, out, _) = p.invoke(&["pin", "add", text], &dev);
        out.trim().strip_prefix("pinned at ").unwrap().to_owned()
    };
    let (edited, gone) = (add("first words"), add("unpinned words"));
    p.invoke(&["pin", "edit", &edited, "second words"], &dev);
    p.invoke(&["pin", "unpin", &gone], &dev);
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let (store, node) = open(&home, At::Compaction).unwrap().unwrap();

    let block = build(&store, &node, At::Compaction).unwrap().answer;

    assert!(block.contains("- [constraint] second words"), "{block}");
    assert!(!block.contains("first words"), "{block}");
    assert!(!block.contains("unpinned words"), "{block}");
}
