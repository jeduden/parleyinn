//! A room created with `parinn room create` takes a pin from this node's
//! device seat in it, and no restore block holds that pin, as no run has a
//! seat in the room (LANE-35, PIN-10): the built core, in an isolated home,
//! every start confined (ENG-12).

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]
#![allow(
    clippy::panic,
    reason = "a start the confinement refuses fails the test with its message"
)]

use std::path::Path;
use std::process::Output;

use serde_json::{Value, json};
use testkit::TempDir;
use testkit::boundary::{Component, Confinement};

const CORE: &str = env!("CARGO_BIN_EXE_parinn");

fn core() -> Confinement {
    Confinement::of(Component::Core).unwrap_or_else(|e| panic!("{e}"))
}

const SESSION: &str = "686aa14f-b535-45bc-9ed0-5400ea84bec7";

/// Runs the hook `name` on its common input fields and `fields`.
#[track_caller]
fn hook(home: &Path, name: &str, fields: &Value) -> Output {
    let mut input = json!({
        "session_id": SESSION,
        "transcript_path": home
            .join(format!(".claude/projects/-w-my-app/{SESSION}.jsonl")),
        "cwd": "/w/my_app",
    });
    for (key, value) in fields.as_object().unwrap() {
        input[key] = value.clone();
    }
    let env = [("PARINN_TEST_HOOK_BUDGET_MS", "20000")];
    core()
        .run_in(
            Path::new(CORE),
            &["hook", name],
            home,
            &env,
            Some(input.to_string().as_bytes()),
        )
        .unwrap_or_else(|e| panic!("{e}"))
}

/// Runs the `SessionStart` hook for a harness session that began as
/// `source`.
#[track_caller]
fn session_start(home: &Path, source: &str) -> Output {
    hook(
        home,
        "SessionStart",
        &json!({"hook_event_name": "SessionStart", "source": source}),
    )
}

fn context(out: &Output) -> String {
    assert!(out.status.success(), "{:?}", out.status);
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        answer["hookSpecificOutput"]["hookEventName"],
        "SessionStart"
    );

    answer["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Runs `args` at a terminal, returning what they print.
#[track_caller]
fn at_terminal(home: &Path, args: &[&str]) -> String {
    let out = core()
        .run_at_terminal(Path::new(CORE), args, home, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_pin_of_a_created_room_reaches_no_restore_block_and_the_record_verifies() {
    let home = TempDir::new().unwrap();
    let room = at_terminal(home.path(), &["room", "create", "release"]);
    let room = room.trim();
    at_terminal(home.path(), &["pin", "add", "A personal pin."]);
    at_terminal(
        home.path(),
        &["pin", "add", "--room", room, "A pin of the created room."],
    );

    for source in ["compact", "startup"] {
        let out = session_start(home.path(), source);
        let restored = String::from_utf8_lossy(&out.stdout);
        assert!(!restored.contains("created room"), "{source}: {restored}");
        if source == "compact" {
            assert!(context(&out).contains("A personal pin."));
        }
    }
    let listed = at_terminal(home.path(), &["pin", "list"]);
    assert!(listed.contains("A pin of the created room."), "{listed}");
    let verified = at_terminal(home.path(), &["verify"]);
    assert!(!verified.contains("void create room"), "{verified}");
}
