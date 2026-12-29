use serde_json::Value;

use administration::home::Home;

use std::error::Error;
use std::num::NonZeroUsize;

use super::*;
use crate::tests::unread_acts::{counted, with_an_unread_act_of_a_replaced_seat};
use crate::tests::{DEV, Process};
use administration::act;
use record::event::{EventKind, Provenance};
use record::id::{RoomId, SeatId, WriterId};
use store::{CommitmentKey, NewEvent, StoredSeat};

pub(super) mod runs;

#[test]
fn the_answer_is_the_harness_s_session_start_output_carrying_the_block() {
    let block = block(&[], &[]);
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

    assert_eq!(of(&home, &sources(dir.path()), At::Compaction, None, 7), "");

    let entries = Log::new(home.audit()).entries().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].counter.as_deref(), Some("restore_failed"));
    assert_eq!(entries[0].operation, "hook SessionStart");
    assert_eq!(entries[0].detail, "node not found");
}

/// I6: a run seat whose certificate hides its seat kind is not skipped.
/// Each hook that restores gives no block and counts the failure.
#[test]
fn a_run_seat_whose_certificate_does_not_read_gives_no_block_and_is_audited() {
    let dir = testkit::TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let mut entropy = key::random::OsEntropy;
    let node = Node::open(&home, &mut store, &mut entropy).unwrap();
    let run = node
        .certify_ingest_seat(&home, &mut store, &mut entropy)
        .unwrap();
    drop(store);
    let conn = rusqlite::Connection::open(home.store()).unwrap();
    let sql = "UPDATE seats SET certificate = '{' WHERE writer = ?1";
    assert_eq!(conn.execute(sql, [run.writer.to_string()]).unwrap(), 1);
    drop(conn);
    let store = Store::open(&home.store()).unwrap();
    assert!(has_history(&store, &node).is_err());

    for at in [At::Compaction, At::Start, At::Prompt] {
        assert_eq!(of(&home, &sources(dir.path()), at, None, 7), "", "{at:?}");
    }

    let entries = Log::new(home.audit()).entries().unwrap();
    let counters: Vec<_> = entries.iter().map(|e| e.counter.as_deref()).collect();
    assert_eq!(counters, [Some("restore_failed"); 3]);
}

/// SEC-12, I6: a quarantine of a replaced device seat may exclude a pin
/// version, so no block is built without reading it.
#[test]
fn an_act_of_a_replaced_device_seat_that_does_not_read_gives_no_block_and_is_audited() {
    let (p, _) = with_an_unread_act_of_a_replaced_seat();
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = Store::open(&home.store()).unwrap();
    let node = Node::find(&home, &store).unwrap();
    let own = act::acts(&store, &node).unwrap();
    assert_eq!(pin::pins(&own).len(), 1, "the node's own acts read");
    drop(store);

    let answer = of(&home, &sources(p.dir.path()), At::Compaction, None, 7);

    assert_eq!(answer, "");
    let failure = ("hook SessionStart".to_owned(), "acts not read".to_owned());
    assert_eq!(counted(&p, "restore_failed"), [failure]);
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

/// The pin budget `sources` set.
fn budget(sources: &configuration::Sources) -> u64 {
    let in_force = settings::in_force_from(sources, &[]);

    limit(&in_force, "pin_budget.max_model_tokens")
}

fn cases(n: usize) -> NonZeroUsize {
    NonZeroUsize::new(n).unwrap()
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
        ambiguous: 0,
        unplaced: 0,
        joins_left_out: 0,
        subagents_unlisted: 0,
        unreadable_quarantine_acts: 0,
        over_limit: false,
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
        ambiguous: 0,
        unplaced: 0,
        joins_left_out: 0,
        subagents_unlisted: 0,
        unreadable_quarantine_acts: 0,
        over_limit: false,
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
    let rooms = RestoreError::Rooms(AdminError::NoHome);

    assert_eq!(store.detail(), "store not read");
    assert_eq!(node.detail(), "node not found");
    assert_eq!(acts.detail(), "acts not read");
    assert_eq!(rooms.detail(), "the run's rooms not read");
    for error in [&store, &node, &acts, &rooms] {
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
        assert_eq!(of(&home, &sources(dir.path()), at, None, 7), "");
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

    assert_eq!(of(&home, &sources(dir.path()), At::Prompt, None, 7), "");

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
        ambiguous: 0,
        unplaced: 0,
        joins_left_out: 0,
        subagents_unlisted: 0,
        unreadable_quarantine_acts: 0,
        over_limit: false,
    };

    assert_eq!(
        noted(Ok(built)),
        ("a".to_owned(), vec![Note::Omitted(cases(3))])
    );
}

#[test]
fn pins_only_some_candidate_runs_qualify_for_are_noted_once_with_their_count() {
    let built = Built {
        answer: "a".to_owned(),
        refused: 0,
        omitted: 0,
        ambiguous: 2,
        unplaced: 0,
        joins_left_out: 0,
        subagents_unlisted: 0,
        unreadable_quarantine_acts: 0,
        over_limit: false,
    };

    assert_eq!(
        noted(Ok(built)),
        ("a".to_owned(), vec![Note::Ambiguous(cases(2))])
    );
    assert_eq!(
        Note::Ambiguous(cases(2)).occurrence("hook SessionStart"),
        Occurrence::Counted {
            kind: Kind::Dropped,
            counter: Counter::RestoreRunAmbiguous,
            operation: "hook SessionStart",
            count: cases(2),
            detail: "pins omitted as they qualify for only some of the runs the block may be for",
        }
    );
}

/// I6: one entry stands for the like cases of one build, and gives how
/// many they are.
#[test]
fn what_a_block_lacks_is_noted_once_for_each_cause_with_its_count() {
    let built = Built {
        answer: "a".to_owned(),
        refused: 0,
        omitted: 0,
        ambiguous: 0,
        unplaced: 4,
        joins_left_out: 2,
        subagents_unlisted: 1,
        unreadable_quarantine_acts: 3,
        over_limit: false,
    };

    let joins = Note::LeftOut(cases(2), JOINS_LEFT_OUT);
    let quarantines = Note::LeftOut(cases(3), QUARANTINES_UNREAD);
    let wanted = [
        Note::Unplaced(cases(4)),
        joins,
        Note::LeftOut(cases(1), SUBAGENTS_UNLISTED),
        quarantines,
    ];
    assert_eq!(noted(Ok(built)).1, wanted);
    assert_eq!(
        joins.occurrence("hook SessionStart"),
        Occurrence::Counted {
            kind: Kind::Failed,
            counter: Counter::RestoreFailed,
            operation: "hook SessionStart",
            count: cases(2),
            detail: JOINS_LEFT_OUT,
        }
    );
}

#[test]
fn each_token_limit_is_the_setting_in_force() {
    let dir = testkit::TempDir::new().unwrap();
    let mut sources = sources(dir.path());
    assert_eq!(budget(&sources), 1_000);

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
    assert_eq!(budget(&sources), 7_000);

    // Lowering it awaits the principal's acceptance (ADM-04).
    std::fs::write(
        &sources.configuration,
        "[pin_budget]\nmax_model_tokens = 7\n",
    )
    .unwrap();
    assert_eq!(budget(&sources), 1_000);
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

/// OPS-01: a pin whose room id does not read has a cause of its own.
#[test]
fn pins_whose_room_id_does_not_read_are_counted_as_rejected() {
    assert_eq!(
        Note::Unplaced(cases(2)).occurrence("hook SessionStart"),
        Occurrence::Counted {
            kind: Kind::Rejected,
            counter: Counter::RestorePinRefused,
            operation: "hook SessionStart",
            count: cases(2),
            detail: "pins omitted as their room id does not read",
        }
    );
}

#[test]
fn a_setting_that_is_no_count_gives_no_tokens() {
    assert_eq!(tokens(Some(&configuration::Value::Integer(7))), 7);
    assert_eq!(tokens(Some(&configuration::Value::Bool(true))), 0);
    assert_eq!(tokens(Some(&configuration::Value::Integer(-7))), 0);
    assert_eq!(tokens(None), 0);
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
    let rooms = restore_block::RunRooms::personal_alone(node.personal_room());
    let none = pin::QualifyingPins::default();

    assert_eq!(
        build(&store, &node, &sources(dir.path()), At::Start, None)
            .unwrap()
            .answer,
        ""
    );
    assert_eq!(
        build(&store, &node, &sources(dir.path()), At::Compaction, None)
            .unwrap()
            .answer,
        answer(
            At::Compaction,
            &block(&pin_lines(&none, &rooms, 0).lines, &[])
        )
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
    let p = Process::new();
    pinned(&p, "b");
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let (store, node) = open(&home, At::Compaction).unwrap().unwrap();
    let acts = act::acts(&store, &node).unwrap();
    let qualifying = pin::qualifying(&store, &node, &acts).unwrap();
    let rooms = restore_block::RunRooms::personal_alone(node.personal_room());
    let of =
        |pins: &pin::QualifyingPins, max_model_tokens| pin_lines(pins, &rooms, max_model_tokens);
    let pins = of(&qualifying, 1_000);
    let none = of(&pin::QualifyingPins::default(), 1_000);
    let omitted = of(&qualifying, 0);
    let (lines, named) = (&pins.lines, &omitted.omitted);
    assert_eq!((pins.held, omitted.omitted_count), (1, 1));

    assert_eq!(block_of(&pins, true), Some(block(lines, &[])));
    assert_eq!(block_of(&pins, false), Some(pins_block(lines, &[])));
    assert_eq!(
        block_of(&omitted, false),
        Some(pins_block(&omitted.lines, named))
    );
    assert_eq!(block_of(&none, true), Some(block(&none.lines, &[])));
    assert_eq!(block_of(&none, false), None);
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
    let elsewhere = StoredSeat {
        writer: WriterId::derive(&[1; 32]),
        seat: SeatId::derive(&RoomId::derive(&[0; 32], &[0; 16]), &[1; 32]),
        room: RoomId::derive(&[0; 32], &[0; 16]),
        ..run.clone()
    };
    store.add_seat(&elsewhere).unwrap();
    let event = |n: u8| NewEvent {
        kind: EventKind::UnparsedLine,
        provenance: Provenance::Unparsed,
        content: serde_json::json!({"text": "hi"}),
        commitment_key: CommitmentKey::from_bytes([n; 32]),
        transcript_timestamp: None,
    };

    // The device seat holds events, and the run seat none yet.
    let first = |writer| store.event(Address::new(writer, Seq::FIRST)).unwrap();
    assert!(first(node.device_writer()).is_some());
    assert!(first(run.writer).is_none());
    assert!(!has_history(&store, &node).unwrap());
    store.append(elsewhere.writer, &[event(1)]).unwrap();
    assert!(!has_history(&store, &node).unwrap());
    store.append(run.writer, &[event(2)]).unwrap();
    assert!(has_history(&store, &node).unwrap());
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
fn omitted_pins_are_counted_as_dropped() {
    assert_eq!(
        Note::Omitted(NonZeroUsize::new(2).unwrap()).occurrence("hook SessionStart"),
        Occurrence::Counted {
            kind: Kind::Dropped,
            counter: Counter::RestorePinOmitted,
            operation: "hook SessionStart",
            count: NonZeroUsize::new(2).unwrap(),
            detail: "pins omitted over the pin budget",
        }
    );
}

#[test]
fn a_build_counts_the_pins_the_budget_in_force_omits() {
    let dir = testkit::TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let mut entropy = key::random::OsEntropy;
    let node = Node::open(&home, &mut store, &mut entropy).unwrap();
    let long = "?".repeat(600);
    for text in [long.as_str(), long.as_str()] {
        let pin = administration::act::Act::PinAdd {
            room: node.personal_room().to_string(),
            pin_type: "constraint".to_owned(),
            priority: 1,
            text: text.to_owned(),
        };
        act::record(&mut store, &node, &pin, &[], &mut entropy).unwrap();
    }
    let sources = sources(dir.path());

    let built = build(&store, &node, &sources, At::Compaction, None).unwrap();

    // The default budget of 1,000 model tokens holds one of the two.
    assert_eq!((built.omitted, built.refused), (1, 0));
}

/// Adds `text` as a pin of `p`'s node and returns the pin's address.
fn pinned(p: &Process, text: &str) -> String {
    let (_, out, _) = p.invoke(&["pin", "add", text], &DEV);

    out.trim().strip_prefix("pinned at ").unwrap().to_owned()
}

/// The answer with the restore block `p`'s node returns after a
/// compaction.
fn restored(p: &Process) -> String {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let (store, node) = open(&home, At::Compaction).unwrap().unwrap();
    let sources = sources(p.parinn_home().as_path());

    build(&store, &node, &sources, At::Compaction, None)
        .unwrap()
        .answer
}

#[test]
fn a_restore_block_carries_a_pin_s_newest_version_and_no_unpinned_pin() {
    let p = Process::new();
    let (edited, gone) = (pinned(&p, "first words"), pinned(&p, "unpinned words"));
    p.invoke(&["pin", "edit", &edited, "second words"], &DEV);
    p.invoke(&["pin", "unpin", &gone], &DEV);

    let block = restored(&p);

    assert!(block.contains("- [constraint] second words"), "{block}");
    assert!(!block.contains("first words"), "{block}");
    assert!(!block.contains("unpinned words"), "{block}");
}

/// PIN-10, SEC-12: the address of the edit is the one after the pin's.
#[test]
fn a_restore_block_carries_no_quarantined_version_of_a_pin() {
    let p = Process::new();
    let pin = pinned(&p, "first words");
    p.invoke(&["pin", "edit", &pin, "second words"], &DEV);
    let (first, _) = Address::parse(&pin).unwrap();
    let edit = Address::new(first.writer, first.seq.next().unwrap()).to_string();

    p.invoke(&["quarantine", "add", "--range", &edit], &DEV);
    let block = restored(&p);
    assert!(block.contains("- [constraint] first words"), "{block}");
    assert!(!block.contains("second words"), "{block}");

    p.invoke(&["quarantine", "add", "--range", &pin], &DEV);
    let block = restored(&p);
    assert!(!block.contains("words"), "{block}");
}

#[test]
fn a_block_over_its_limit_is_noted_once_as_failed_and_the_answer_is_kept() {
    let built = Built {
        answer: "a".to_owned(),
        refused: 0,
        omitted: 0,
        ambiguous: 0,
        unplaced: 0,
        joins_left_out: 0,
        subagents_unlisted: 0,
        unreadable_quarantine_acts: 0,
        over_limit: true,
    };

    assert_eq!(noted(Ok(built)), ("a".to_owned(), vec![Note::OverLimit]));
    assert_eq!(
        Note::OverLimit.occurrence("hook SessionStart"),
        Occurrence::Degraded {
            kind: Kind::Failed,
            counter: Counter::RestoreOverLimit,
            operation: "hook SessionStart",
            detail: "restore block over its total limit",
        }
    );
}

/// The restore block of the harness session [`runs::SESSION`] at `at`,
/// and how many pins it omits as they qualify for only some candidate
/// runs.
fn block_at(runs: &runs::Runs, at: At) -> (String, usize) {
    let session = Some(runs::SESSION);
    let built = build(&runs.store, &runs.node, &runs.sources(), at, session).unwrap();
    let answer: Value = serde_json::from_str(&built.answer).unwrap();
    let block = answer["hookSpecificOutput"]["additionalContext"].as_str();

    (block.unwrap().to_owned(), built.ambiguous)
}

#[test]
fn a_pin_of_a_joined_room_restores_under_its_id_and_one_of_another_room_never() {
    let mut runs = runs::Runs::new();
    let (main, room, unjoined) = (runs.run(runs::SESSION, None), runs.room(), runs.room());
    runs.pin(&room, "Use the staging database.");
    runs.pin(&unjoined, "Of a room the run is not in.");
    let under = format!(
        "Room {}:\n- [constraint] Use the staging database.",
        room.room
    );
    assert!(!block_at(&runs, At::Compaction).0.contains("staging"));

    runs.join(&main, &room);

    for at in [At::Compaction, At::Start, At::Prompt] {
        let (block, ambiguous) = block_at(&runs, at);
        assert!(block.contains(&under), "{at:?}: {block}");
        assert!(!block.contains("not in"), "{at:?}: {block}");
        assert!(
            !block.contains(&unjoined.room.to_string()),
            "{at:?}: {block}"
        );
        assert_eq!(ambiguous, 0, "{at:?}");
    }
}

/// PIN-10, SEC-12: a quarantined version is absent, of a joined room's pin
/// as of the personal room's.
#[test]
fn a_quarantined_pin_version_of_a_joined_room_leaves_the_block() {
    let mut runs = runs::Runs::new();
    let (main, room) = (runs.run(runs::SESSION, None), runs.room());
    let pin = runs.pin(&room, "Use the staging database.");
    let edited = runs.edit(&room, pin, "Use the production database.");
    runs.join(&main, &room);

    for (quarantined, held) in [
        (None, Some("production")),
        (Some(edited), Some("staging")),
        (Some(pin), None),
    ] {
        quarantined.into_iter().for_each(|v| runs.quarantine(v));

        for at in [At::Compaction, At::Start, At::Prompt] {
            let (block, _) = block_at(&runs, at);
            let found = ["production", "staging"]
                .into_iter()
                .find(|t| block.contains(t));
            assert_eq!(found, held, "{at:?}: {block}");
        }
    }
}

#[test]
fn an_ambiguous_compaction_names_the_pins_of_a_room_only_some_run_joined() {
    let mut runs = runs::Runs::new();
    let (main, room) = (runs.run(runs::SESSION, None), runs.room());
    let id = runs.pin(&room, "Use the staging database.");
    runs.join(&main, &room);
    let subagent = runs.run(runs::SESSION, Some("a1"));

    let (block, ambiguous) = block_at(&runs, At::Compaction);

    assert_eq!(ambiguous, 1);
    assert!(!block.contains("staging"), "{block}");
    assert!(
        block.contains(&format!("- {id} in room {}\n", room.room)),
        "{block}"
    );
    // A start is the main agent's, so nothing is ambiguous about it.
    let (block, ambiguous) = block_at(&runs, At::Start);
    assert!(block.contains("staging") && ambiguous == 0, "{block}");

    // Once it qualifies for every candidate run, it restores again.
    runs.join_under(&main, &subagent, &room);
    let (block, ambiguous) = block_at(&runs, At::Compaction);
    assert!(block.contains("staging") && ambiguous == 0, "{block}");
}

#[test]
fn a_compaction_holds_a_rooms_pins_until_a_subagent_with_no_seat_there_starts() {
    let mut runs = runs::Runs::new();
    let (main, room) = (runs.run(runs::SESSION, None), runs.room());
    let id = runs.pin(&room, "Use the staging database.");
    runs.join(&main, &room);
    for agent in ["a1", "a2"] {
        let subagent = runs.run(runs::SESSION, Some(agent));
        runs.join_under(&main, &subagent, &room);
    }

    let (block, ambiguous) = block_at(&runs, At::Compaction);
    assert!(block.contains("staging") && ambiguous == 0, "{block}");

    runs.run(runs::SESSION, Some("a3"));

    let (block, ambiguous) = block_at(&runs, At::Compaction);
    assert!(!block.contains("staging") && ambiguous == 1, "{block}");
    let named = format!("- {id} in room {}\n", room.room);
    assert!(block.contains(&named), "{block}");
}

/// INJ-05's case: the subagent started under this MCP server, so it joined
/// only the room its main run joined under it.
#[test]
fn a_compaction_names_the_pins_of_a_room_joined_under_an_earlier_server_alone() {
    let mut runs = runs::Runs::new();
    let (earlier, main) = (runs.run(runs::SESSION, None), runs.run(runs::SESSION, None));
    let (first, second) = (runs.room(), runs.room());
    let id = runs.pin(&first, "Use the staging database.");
    runs.pin(&second, "Read only the docs directory.");
    runs.join(&earlier, &first);
    runs.join(&main, &second);
    let subagent = runs.run(runs::SESSION, Some("a1"));
    runs.join_under(&main, &subagent, &second);

    let (block, ambiguous) = block_at(&runs, At::Compaction);

    let held = format!(
        "Room {}:\n- [constraint] Read only the docs directory.",
        second.room
    );
    assert!(block.contains(&held), "{block}");
    assert!(!block.contains("staging") && ambiguous == 1, "{block}");
    let named = format!("- {id} in room {}\n", first.room);
    assert!(block.contains(&named), "{block}");
}

#[test]
fn a_hook_s_block_is_that_of_the_harness_session_its_input_names() {
    let mut runs = runs::Runs::new();
    let (main, room) = (runs.run(runs::SESSION, None), runs.room());
    runs.pin(&room, "Use the staging database.");
    runs.join(&main, &room);
    runs.run("s2", None);

    assert!(compacted(&runs, Some(runs::SESSION)).contains("staging"));
    assert!(!compacted(&runs, Some("s2")).contains("staging"));
    // Of no harness session it names, the block may be of either run.
    let block = compacted(&runs, None);
    assert!(!block.contains("staging"), "{block}");
    assert!(block.contains(&room.room.to_string()), "{block}");
    assert_eq!(counters(&runs), ["restore_run_ambiguous"]);
}

/// The answer of the hook after a compaction of `harness_session`.
fn compacted(runs: &runs::Runs, harness_session: Option<&str>) -> String {
    let input = HookInput {
        session_id: harness_session.map(str::to_owned),
        source: Some("compact".to_owned()),
        ..HookInput::default()
    };

    returned(&runs.home, &runs.sources(), Hook::SessionStart, &input, 7)
}

/// The counters the audit log of `runs`' node feeds, in its order.
fn counters(runs: &runs::Runs) -> Vec<String> {
    let entries = Log::new(runs.home.audit()).entries().unwrap();

    entries.into_iter().filter_map(|e| e.counter).collect()
}

/// I3, I6: one damaged join costs no other run its pins, and is counted.
#[test]
fn a_join_that_cannot_be_read_back_costs_no_other_run_its_pins_and_is_counted() {
    let mut runs = runs::Runs::new();
    let (main, room) = (runs.run(runs::SESSION, None), runs.room());
    let other = runs.run("s2", None);
    let pin = runs.pin(&room, "Use the staging database.");
    runs.join(&other, &room);
    runs.damage_joins();
    runs.join(&main, &room);

    let block = compacted(&runs, Some(runs::SESSION));

    assert!(block.contains("staging"), "{block}");
    assert_eq!(counters(&runs), ["restore_failed"]);
    // Its own run's block names the pin it may lack, by id and room id.
    let block = compacted(&runs, Some("s2"));
    assert!(!block.contains("staging"), "{block}");
    assert!(
        block.contains(&format!("{pin} in room {}", room.room)),
        "{block}"
    );
    let counted = ["restore_failed", "restore_run_ambiguous", "restore_failed"];
    assert_eq!(counters(&runs), counted);
}

/// I6: a join that names no ask of this node's principal gives the run no
/// room, and is counted, as the run may miss that room's pins.
#[test]
fn a_join_on_no_ask_gives_a_run_no_room_and_is_counted() {
    let mut runs = runs::Runs::new();
    let (main, room) = (runs.run(runs::SESSION, None), runs.room());
    runs.pin(&room, "Use the staging database.");
    runs.join(&main, &room);
    runs.change_asks();

    let block = compacted(&runs, Some(runs::SESSION));

    assert!(!block.contains("staging"), "{block}");
    assert_eq!(counters(&runs), ["restore_failed"]);
}

/// I5, I6: a quarantine that does not read whole is counted, as the block
/// may lack a pin it was not to exclude.
#[test]
fn a_quarantine_that_does_not_read_whole_is_counted_once_for_a_block() {
    let mut runs = runs::Runs::new();
    runs.run(runs::SESSION, None);
    let room = runs.room();
    let pin = runs.pin(&room, "Use the staging database.");
    runs.quarantine(pin);
    runs.damage_quarantines();

    compacted(&runs, Some(runs::SESSION));

    let entries = Log::new(runs.home.audit()).entries().unwrap();
    let said: Vec<_> = entries.iter().map(|e| e.detail.as_str()).collect();
    assert_eq!(said, [format!("1 {QUARANTINES_UNREAD}")]);
    assert_eq!(counters(&runs), ["restore_failed"]);
}

/// I3: a hook that names no harness session may be of a run the record
/// does not hold yet, so it restores no created room's pins and names them.
#[test]
fn a_compaction_of_no_named_harness_session_names_a_joined_rooms_pins() {
    let mut runs = runs::Runs::new();
    let (main, room) = (runs.run(runs::SESSION, None), runs.room());
    let pin = runs.pin(&room, "Use the staging database.");
    runs.join(&main, &room);

    let block = compacted(&runs, None);

    assert!(!block.contains("staging"), "{block}");
    assert!(block.contains(&pin.to_string()), "{block}");
}

/// I6: subagents that cannot be listed leave a compaction ambiguous, and
/// that failure is counted beside the pins it has the block name.
#[test]
fn subagents_that_cannot_be_listed_are_noted_as_a_failure() {
    let mut runs = runs::Runs::new();
    let (main, room) = (runs.run(runs::SESSION, None), runs.room());
    runs.pin(&room, "Use the staging database.");
    runs.join(&main, &room);
    let transcript = runs.transcript(runs::SESSION, Some("a1"));
    let directory = transcript.parent().unwrap();
    std::fs::create_dir_all(directory.parent().unwrap()).unwrap();
    std::fs::write(directory, "no directory").unwrap();

    compacted(&runs, Some(runs::SESSION));

    let entries = Log::new(runs.home.audit()).entries().unwrap();
    let said: Vec<_> = entries.iter().map(|e| e.detail.as_str()).collect();
    let unlisted = format!("1 {SUBAGENTS_UNLISTED}");
    assert!(said.contains(&unlisted.as_str()), "{said:?}");
    assert!(counters(&runs).contains(&"restore_failed".to_owned()));
}
