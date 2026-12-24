//! A backup the built core writes (ADM-06, SEC-10, PRV-08): `backup
//! create` succeeds, which it does only once the copy passes verify, and
//! the home's audit log records it; the copy's audit chain verifies, its
//! store holds every event identically with as many payloads, and no file
//! of it holds one of the node's keys, a prompt commitment's included, in
//! an isolated home, every start confined (ENG-12).

#![allow(
    clippy::unwrap_used,
    reason = "a test's helpers unwrap: a failure is the assertion"
)]
#![allow(
    clippy::panic,
    reason = "a start the confinement refuses fails the test with its message"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use audit::log::Log;
use serde_json::{Value, json};
use store::Store;
use testkit::TempDir;
use testkit::boundary::{Component, Confinement};

const CORE: &str = env!("CARGO_BIN_EXE_parinn");

/// The harness session of the prompt.
const SESSION: &str = "686aa14f-b535-45bc-9ed0-5400ea84bec7";

/// A long prompt, so that its content is kept as a payload.
fn long() -> String {
    "rename the module ".repeat(1000)
}

fn core() -> Confinement {
    Confinement::of(Component::Core).unwrap_or_else(|e| panic!("{e}"))
}

/// Runs the core at a terminal, as a person does, and requires success.
#[track_caller]
fn parinn(home: &Path, args: &[&str]) -> String {
    let out = core()
        .run_at_terminal(Path::new(CORE), args, home, &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    String::from_utf8(out.stdout).unwrap()
}

/// Runs the `UserPromptSubmit` hook handler, which keeps a prompt
/// commitment under a key of its own, with a hook budget the development
/// build's seam sets long enough for the confinement's trace.
#[track_caller]
fn submit_prompt(home: &Path, transcript: &Path) {
    let input = json!({
        "session_id": SESSION,
        "transcript_path": transcript,
        "cwd": "/w/my-app",
        "prompt_id": "p1",
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": "continue",
    });
    let out = core()
        .run_in(
            Path::new(CORE),
            &["hook", "UserPromptSubmit"],
            home,
            &[("PARINN_TEST_HOOK_BUDGET_MS", "20000")],
            Some(input.to_string().as_bytes()),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
}

/// A home holding a pin, an ingested prompt and a prompt commitment, and
/// a backup of it.
fn backed_up() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    parinn(home, &["pin", "add", "Never push to main."]);
    let transcripts = home.join(".claude/projects/-w-my-app");
    fs::create_dir_all(&transcripts).unwrap();
    let path = transcripts.join(format!("{SESSION}.jsonl"));
    let line = json!({
        "type": "user",
        "sessionId": SESSION,
        "uuid": "0b1c1f9e-5c5a-4b8e-9a63-3f0f7c1d2a11",
        "message": {"role": "user", "content": long()},
    });
    fs::write(&path, format!("{line}\n")).unwrap();
    parinn(home, &["ingest", "--path", path.to_str().unwrap()]);
    submit_prompt(home, &path);
    let copy = home.join("copy");
    let said: Value = serde_json::from_str(&parinn(
        home,
        &["backup", "create", copy.to_str().unwrap(), "--json"],
    ))
    .unwrap();
    assert!(said["events"].as_u64().unwrap() > 1, "{said}");

    (dir, copy)
}

/// Every writer's events in the store at `path`.
fn events(path: &Path) -> BTreeMap<String, String> {
    let store = Store::open_read_only(path).unwrap();

    store
        .writers()
        .unwrap()
        .into_iter()
        .map(|w| (w.to_string(), format!("{:?}", store.log(w).unwrap())))
        .collect()
}

/// Every file below `dir`, by its path within it.
fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for item in fs::read_dir(next).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let bytes = fs::read(&path).unwrap();
                out.push((path.strip_prefix(dir).unwrap().to_path_buf(), bytes));
            }
        }
    }

    out
}

#[test]
fn a_backup_holds_every_event_of_the_home_identically_and_its_audit_chain() {
    let (dir, copy) = backed_up();
    let home = dir.path().join(".parinn");

    assert_eq!(
        events(&copy.join("store.db")),
        events(&home.join("store.db"))
    );
    let payloads = files(&copy.join("payloads"));
    assert!(!payloads.is_empty());
    assert_eq!(payloads.len(), files(&home.join("payloads")).len());
    let checked = Log::new(copy.join("audit")).verify().unwrap();
    assert!(checked.entries > 0);
    let entries = Log::new(home.join("audit")).entries().unwrap();
    let started: Vec<&str> = entries.iter().filter_map(|e| e.started_backup()).collect();
    assert_eq!(started, [fs::canonicalize(copy).unwrap().to_str().unwrap()]);
}

/// The key of the home's prompt commitment, as the store keeps it and as
/// bytes.
fn prompt_commitment_key(home: &Path) -> [(PathBuf, Vec<u8>); 2] {
    let store = Store::open_read_only(&home.join(".parinn/store.db")).unwrap();
    let Some(store::PromptState::Held(held)) = store.prompt_commitment(SESSION, "p1").unwrap()
    else {
        panic!("the store holds no key of the prompt commitment");
    };

    [
        (
            "of a prompt commitment, as text".into(),
            held.key.to_hex().into_bytes(),
        ),
        (
            "of a prompt commitment".into(),
            held.key.as_bytes().to_vec(),
        ),
    ]
}

#[test]
fn a_backup_holds_no_key_of_the_node() {
    let (dir, copy) = backed_up();
    let mut keys = files(&dir.path().join(".parinn/keys"));
    assert!(!keys.is_empty(), "this home keeps its keys in files");
    keys.extend(prompt_commitment_key(dir.path()));

    for (path, bytes) in files(&copy) {
        let name = path.to_str().unwrap();
        assert!(
            name == "store.db"
                || name == "search_index"
                || name.starts_with("payloads/")
                || name.starts_with("audit/audit-"),
            "{name}"
        );
        for (key, secret) in &keys {
            assert!(
                !bytes.windows(secret.len()).any(|w| w == secret),
                "{name} holds the key {}",
                key.display()
            );
        }
    }
}
