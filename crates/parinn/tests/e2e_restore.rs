//! A pin survives one compaction (INJ-01, thin path; I3): the built core
//! adds a pin at a terminal, then the `SessionStart` hook with source
//! `compact` returns a restore block holding the pin's text word for
//! word, in an isolated home, every start confined (ENG-12).

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]
#![allow(
    clippy::panic,
    reason = "a start the confinement refuses fails the test with its message"
)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Output;

use audit::log::Log;
use envelope::tokens::estimate;
use serde_json::{Value, json};
use testkit::TempDir;
use testkit::boundary::{Component, Confinement};

const CORE: &str = env!("CARGO_BIN_EXE_parinn");
const HINT: &str = "The event_search recall tool reaches the full history.";
const PIN: &str = "Never push to main; open a pull request instead.";

fn core() -> Confinement {
    Confinement::of(Component::Core).unwrap_or_else(|e| panic!("{e}"))
}

/// Adds `text` as a constraint pin, as the person does at a terminal.
#[track_caller]
fn add_pin(home: &Path, text: &str) {
    add(home, "constraint", text);
}

/// Adds `text` as a pin of `pin_type`.
#[track_caller]
fn add(home: &Path, pin_type: &str, text: &str) {
    let out = core()
        .run_at_terminal(
            Path::new(CORE),
            &["pin", "add", "--type", pin_type, text],
            home,
            &[],
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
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

/// Runs the `SessionStart` hook for a session that began as `source`.
#[track_caller]
fn session_start(home: &Path, source: &str) -> Output {
    hook(
        home,
        "SessionStart",
        &json!({"hook_event_name": "SessionStart", "source": source}),
    )
}

/// The detail and counter of every audit entry.
#[track_caller]
fn audit_log(home: &Path) -> String {
    Log::new(home.join(".parinn/audit"))
        .entries()
        .unwrap()
        .iter()
        .map(|e| {
            format!(
                "{} {}\n",
                e.detail,
                e.counter.as_deref().unwrap_or_default()
            )
        })
        .collect()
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

#[test]
fn a_pin_survives_one_compaction_in_the_restore_block_word_for_word() {
    let home = TempDir::new().unwrap();
    add_pin(home.path(), PIN);

    let block = context(&session_start(home.path(), "compact"));

    assert!(block.starts_with("<parinn-restore v=\"1\">\n"), "{block}");
    assert!(
        block.ends_with(&format!("\n{HINT}\n</parinn-restore>")),
        "{block}"
    );
    assert!(block.contains(&format!("- [constraint] {PIN}")), "{block}");
}

#[test]
fn a_compaction_with_no_restoring_pin_returns_the_recall_hint_alone() {
    let home = TempDir::new().unwrap();

    // A fact pin restores nothing; adding it makes the node.
    add(home.path(), "fact", PIN);
    let block = context(&session_start(home.path(), "compact"));

    assert_eq!(
        block,
        format!("<parinn-restore v=\"1\">\n{HINT}\n</parinn-restore>")
    );
}

/// Ingests a recorded prompt as the harness session's transcript, so the
/// personal room holds history.
#[track_caller]
fn ingest_history(home: &Path) {
    let dir = home.join(".claude/projects/-w-my-app");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{SESSION}.jsonl"));
    let line = json!({
        "type": "user",
        "sessionId": SESSION,
        "uuid": "0b1c1f9e-5c5a-4b8e-9a63-3f0f7c1d2a11",
        "message": {"role": "user", "content": "rename the module"},
    });
    std::fs::write(&path, format!("{line}\n")).unwrap();
    let out = core()
        .run_in(
            Path::new(CORE),
            &["ingest", "--path", path.to_str().unwrap()],
            home,
            &[],
            None,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn a_fresh_start_returns_the_pins_and_the_hint_only_once_the_room_has_history() {
    for source in ["startup", "resume", "clear", "fork"] {
        let home = TempDir::new().unwrap();
        add_pin(home.path(), PIN);

        let block = context(&session_start(home.path(), source));
        assert!(block.contains(&format!("- [constraint] {PIN}")), "{block}");
        assert!(!block.contains(HINT), "{block}");

        ingest_history(home.path());
        let block = context(&session_start(home.path(), source));
        assert!(block.contains(&format!("- [constraint] {PIN}")), "{block}");
        assert!(
            block.ends_with(&format!("\n{HINT}\n</parinn-restore>")),
            "{block}"
        );
    }
}

#[test]
fn a_fresh_start_with_nothing_to_restore_returns_nothing_and_counts_nothing() {
    let home = TempDir::new().unwrap();

    // No node yet: the first start of a fresh install.
    let out = session_start(home.path(), "startup");
    assert!(out.status.success());
    assert!(out.stdout.is_empty(), "{:?}", out.stdout);

    // A node whose room holds no history and no restoring pin.
    add(home.path(), "fact", PIN);
    let out = session_start(home.path(), "startup");
    assert!(out.stdout.is_empty(), "{:?}", out.stdout);
    assert!(!audit_log(home.path()).contains("restore_failed"));

    // The control: a compaction in a home with no node does count one.
    let home = TempDir::new().unwrap();
    session_start(home.path(), "compact");
    assert!(audit_log(home.path()).contains("restore_failed"));
}

/// Runs the `UserPromptSubmit` hook.
#[track_caller]
fn prompt(home: &Path) -> Output {
    hook(
        home,
        "UserPromptSubmit",
        &json!({"prompt_id": "p1", "prompt": "continue", "hook_event_name": "UserPromptSubmit"}),
    )
}

#[test]
fn a_prompt_returns_a_restore_block_only_while_on_prompt_is_on_and_audits_it() {
    let home = TempDir::new().unwrap();
    add_pin(home.path(), PIN);

    let out = prompt(home.path());
    assert!(out.status.success());
    assert!(out.stdout.is_empty(), "{:?}", out.stdout);
    assert!(!audit_log(home.path()).contains("UserPromptSubmit injection"));

    // Owner-only, as the home wants its configuration.
    let config = home.path().join(".parinn/config.toml");
    std::fs::write(&config, "[restore_block]\non_prompt = true\n").unwrap();
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o600)).unwrap();
    let out = prompt(home.path());

    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        answer["hookSpecificOutput"]["hookEventName"],
        "UserPromptSubmit"
    );
    let block = answer["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(block.contains(&format!("- [constraint] {PIN}")), "{block}");
    assert!(audit_log(home.path()).contains("UserPromptSubmit injection"));
}

/// Writes `toml` as the person's configuration, owner-only as the home
/// wants it, and accepts it: a lower pin budget applies only then
/// (ADM-04).
#[track_caller]
fn configure(home: &Path, toml: &str) {
    let config = home.join(".parinn/config.toml");
    std::fs::write(&config, toml).unwrap();
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o600)).unwrap();
    let out = core()
        .run_at_terminal(Path::new(CORE), &["configuration", "accept"], home, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(out.status.success(), "{out:?}");
}

/// Adds a pin and returns the id `parinn pin add` prints for it.
#[track_caller]
fn pinned(home: &Path, pin_type: &str, text: &str) -> String {
    let out = core()
        .run_at_terminal(
            Path::new(CORE),
            &["pin", "add", "--type", pin_type, text],
            home,
            &[],
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let printed = String::from_utf8_lossy(&out.stdout).into_owned();

    printed
        .trim()
        .strip_prefix("pinned at ")
        .unwrap_or_else(|| panic!("{printed}"))
        .to_owned()
}

/// Sets `text` as the intent of the room that holds the person's pins,
/// as they do at a terminal.
#[track_caller]
fn set_intent(home: &Path, text: &str) {
    let run = |args: &[&str]| {
        let out = core()
            .run_at_terminal(Path::new(CORE), args, home, &[])
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(out.status.success(), "{out:?}");
        out.stdout
    };
    let listed: Value = serde_json::from_slice(&run(&["pin", "list", "--json"])).unwrap();
    let room = listed["pins"][0]["room"].as_str().unwrap();

    run(&["intent", "set", room, text]);
}

#[test]
fn pins_over_the_budget_are_omitted_whole_named_by_id_counted_and_audited() {
    let home = TempDir::new().unwrap();
    let long = format!("Long: {}", "keep the module small. ".repeat(20));
    let first = format!("Constraint one: {long}");
    let second = format!("Constraint two: {long}");
    let one = pinned(home.path(), "constraint", &first);
    let two = pinned(home.path(), "constraint", &second);
    set_intent(home.path(), "Ship the milestone.");
    // Room for the intent and the first constraint alone.
    let budget = estimate("Ship the milestone.") + estimate(&first);
    configure(
        home.path(),
        &format!("[pin_budget]\nmax_model_tokens = {budget}\n"),
    );

    let block = context(&session_start(home.path(), "compact"));

    assert!(
        block.contains(&format!(
            "- [intent] Ship the milestone.\n- [constraint] {first}\n"
        )),
        "{block}"
    );
    assert!(!block.contains(&second), "{block}");
    assert!(!block.contains("Constraint two"), "{block}");
    let room = block
        .split_once(&format!("- {two} in room "))
        .unwrap_or_else(|| panic!("{block}"))
        .1
        .split('\n')
        .next()
        .unwrap();
    assert!(record::id::RoomId::parse(room).is_ok(), "{block}");
    assert!(!block.contains(&format!("- {one} in room")), "{block}");
    assert!(
        block.contains("Pins omitted over the pin budget, by id and room id: 1\n"),
        "{block}"
    );
    let audited = audit_log(home.path());
    assert!(
        audited.contains("1 pins omitted over the pin budget restore_pin_omitted"),
        "{audited}"
    );

    // With room for none (the least the key takes), the block still names every pin, at a start
    // with no history and on a prompt too.
    configure(
        home.path(),
        "[pin_budget]\nmax_model_tokens = 1\n[restore_block]\non_prompt = true\n",
    );
    for out in [session_start(home.path(), "startup"), prompt(home.path())] {
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        let block = answer["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert!(
            block.contains("Pins omitted over the pin budget, by id and room id: 3\n"),
            "{block}"
        );
        for id in [&one, &two] {
            assert!(block.contains(&format!("- {id} in room ")), "{block}");
        }
        assert!(!block.contains("verbatim"), "{block}");
    }
    let audited = audit_log(home.path());
    assert!(
        audited.contains("3 pins omitted over the pin budget"),
        "{audited}"
    );
    assert!(audited.contains("UserPromptSubmit injection"), "{audited}");
}

#[test]
fn a_block_its_pins_keep_over_the_restore_block_limit_is_kept_whole_audited_and_counted() {
    let home = TempDir::new().unwrap();
    let text = format!("Long: {}", "keep the module small. ".repeat(20));
    pinned(home.path(), "constraint", &text);
    let restored = |limit: u64| {
        configure(
            home.path(),
            &format!("[restore_block]\nmax_model_tokens = {limit}\n"),
        );
        context(&session_start(home.path(), "compact"))
    };

    let within = restored(2_000);
    let audited = audit_log(home.path());
    assert!(!audited.contains("restore_over_limit"), "{audited}");

    // A block of exactly the limit is not over it.
    assert_eq!(restored(estimate(&within)), within);
    let audited = audit_log(home.path());
    assert!(!audited.contains("restore_over_limit"), "{audited}");

    let over = restored(estimate(&within) - 1);
    assert_eq!(over, within);
    let audited = audit_log(home.path());
    assert!(
        audited.contains("restore block over its total limit restore_over_limit"),
        "{audited}"
    );
}

/// Runs `parinn` with `args` as the person does at a terminal: whether it
/// succeeded, and what the terminal shows.
#[track_caller]
fn at_terminal(home: &Path, args: &[&str]) -> (bool, String) {
    let out = core()
        .run_at_terminal(Path::new(CORE), args, home, &[])
        .unwrap_or_else(|e| panic!("{e}"));

    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

/// PIN-10, SEC-12: a principal quarantines a pin by the address
/// `parinn pin add` gave them, and each later version by the address the
/// verb names.
#[test]
fn a_quarantined_pin_leaves_the_restore_block_until_its_release() {
    let home = TempDir::new().unwrap();
    let home = home.path();
    let pin = pinned(home, "constraint", PIN);
    let edited = "Never push to main; ask first.";
    let done = |args: &[&str]| {
        let (succeeded, shown) = at_terminal(home, args);
        assert!(succeeded, "{args:?}: {shown}");
        shown
    };
    let restores = |text: Option<&str>| {
        let block = context(&session_start(home, "compact"));
        for each in [PIN, edited] {
            let line = format!("- [constraint] {each}");
            assert_eq!(block.contains(&line), text == Some(each), "{block}");
        }
    };

    done(&["pin", "edit", &pin, edited]);
    let shown = done(&["quarantine", "add", "--range", &pin]);
    restores(Some(edited));
    let (_, named) = shown
        .split_once(&format!("pin {pin} restores by version 2, at "))
        .unwrap_or_else(|| panic!("{shown}"));
    let second = named.trim();
    done(&["quarantine", "add", "--range", second]);
    restores(None);
    done(&["quarantine", "release", "--range", &pin]);
    restores(Some(PIN));
    done(&["quarantine", "release", "--range", second]);
    restores(Some(edited));

    // A run leaves residual risks open, and nothing accepts them.
    ingest_history(home);
    let (succeeded, shown) = at_terminal(home, &["quarantine", "add", "--range", second]);
    assert!(!succeeded, "{shown}");
    assert!(shown.contains("these residual risks are open"), "{shown}");
    let removes = format!("it would remove version 2 of pin {pin} from restore blocks");
    assert!(shown.contains(&removes), "{shown}");
    restores(Some(edited));
}
