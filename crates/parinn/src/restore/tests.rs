use serde_json::Value;

use administration::home::Home;

use super::*;

#[test]
fn the_answer_is_the_harness_s_session_start_output_carrying_the_block() {
    let pin = administration::pin::Pin {
        seq: record::id::Seq::new(1).unwrap(),
        room: "r".to_owned(),
        pin_type: "constraint".to_owned(),
        priority: 1,
        text: "b".to_owned(),
    };
    let block = block(&[pin]).text.unwrap();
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
}

fn noted(built: Result<Built, &'static str>) -> (String, Vec<(Counter, Kind, &'static str)>) {
    let seen = std::cell::RefCell::new(Vec::new());
    let answer = report(built, &|counter, kind, detail| {
        seen.borrow_mut().push((counter, kind, detail));
    });

    (answer, seen.into_inner())
}

#[test]
fn each_pin_left_out_is_noted_and_the_answer_is_kept() {
    let built = Built {
        answer: Some("a".to_owned()),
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
fn no_block_and_nothing_refused_notes_nothing_and_a_failure_is_noted_once() {
    let none = Built {
        answer: None,
        refused: 0,
    };

    assert_eq!(noted(Ok(none)), (String::new(), Vec::new()));
    assert_eq!(
        noted(Err("store not read")),
        (
            String::new(),
            vec![(Counter::RestoreFailed, Kind::Failed, "store not read")]
        )
    );
}
