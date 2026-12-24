//! A backup the built core writes (ADM-06, SEC-10): `backup create`
//! succeeds, which it does only once the copy passes verify; the copy's
//! audit chain verifies, its store holds every event identically with as
//! many payloads, and no file of it holds one of the node's keys, in an
//! isolated home, every start confined (ENG-12).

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

/// A long prompt, so that its content is kept as a payload.
fn long() -> String {
    "rename the module ".repeat(1000)
}

/// Runs the core at a terminal, as a person does, and requires success.
#[track_caller]
fn parinn(home: &Path, args: &[&str]) -> String {
    let core = Confinement::of(Component::Core).unwrap_or_else(|e| panic!("{e}"));
    let out = core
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

/// A home holding a pin and an ingested prompt, and a backup of it.
fn backed_up() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let home = dir.path();
    parinn(home, &["pin", "add", "Never push to main."]);
    let transcripts = home.join(".claude/projects/-w-my-app");
    fs::create_dir_all(&transcripts).unwrap();
    let path = transcripts.join("686aa14f-b535-45bc-9ed0-5400ea84bec7.jsonl");
    let line = json!({
        "type": "user",
        "sessionId": "686aa14f-b535-45bc-9ed0-5400ea84bec7",
        "uuid": "0b1c1f9e-5c5a-4b8e-9a63-3f0f7c1d2a11",
        "message": {"role": "user", "content": long()},
    });
    fs::write(&path, format!("{line}\n")).unwrap();
    parinn(home, &["ingest", "--path", path.to_str().unwrap()]);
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
}

#[test]
fn a_backup_holds_no_key_of_the_node() {
    let (dir, copy) = backed_up();
    let keys = files(&dir.path().join(".parinn/keys"));
    assert!(!keys.is_empty(), "this home keeps its keys in files");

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
