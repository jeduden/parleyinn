use serde_json::Value;

use administration::home::Home;

use std::error::Error;

use super::*;

#[test]
fn the_answer_is_the_harness_s_session_start_output_carrying_the_block() {
    let pin = administration::pin::Pin {
        earlier: Vec::new(),
        seq: record::id::Seq::new(1).unwrap(),
        current: record::id::Seq::new(1).unwrap(),
        room: "r".to_owned(),
        pin_type: "constraint".to_owned(),
        priority: 1,
        text: "b".to_owned(),
    };
    let block = block(&pin_lines(&[pin]).lines);
    let answer: Value = serde_json::from_str(&answer(&block)).unwrap();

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

    assert_eq!(of(&home, 7), "");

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
    let (store, node) = open(&home).unwrap();

    let block = after_compaction(&store, &node).unwrap().answer;

    assert!(block.contains("- [constraint] second words"), "{block}");
    assert!(!block.contains("first words"), "{block}");
    assert!(!block.contains("unpinned words"), "{block}");
}
