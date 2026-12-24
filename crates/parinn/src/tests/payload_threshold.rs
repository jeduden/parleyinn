//! The parinn tests of `payload.threshold_bytes`: whichever command
//! appends an event keeps to it (REC-09), and what derives from the event
//! still does.

use std::collections::BTreeSet;

use configuration::key::{Acceptance, key};

use super::*;

/// Runs `args` in `p`, which succeeds, and returns what stdout says.
fn ran(p: &Process, args: &[&str]) -> String {
    let (code, out, err) = p.invoke(args, &DEV);
    assert_eq!(code, EXIT_OK, "{args:?}: {err}");

    out
}

/// A process whose configuration sends every content to the payload
/// store.
fn payloads_only() -> Process {
    let p = Process::new();
    p.configure("payload.threshold_bytes = 1\n");

    p
}

/// The kinds of `p`'s events that hold something in `column`.
fn kinds(p: &Process, column: &str) -> BTreeSet<String> {
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    let held = format!("SELECT DISTINCT kind FROM events WHERE {column} IS NOT NULL");
    let mut statement = conn.prepare(&held).unwrap();

    statement
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Holds that no event of `p` keeps its content inline, and that each of
/// `appended` is a kind of one that keeps it in the payload store.
fn assert_in_payloads(p: &Process, appended: &[&str]) {
    assert_eq!(kinds(p, "content"), BTreeSet::new(), "held inline");
    let held = kinds(p, "payload");
    for kind in appended {
        assert!(held.contains(*kind), "no {kind} in {held:?}");
    }
}

/// The store opens under the threshold before the principal acts in it are
/// read, so none may hold a change of it back (ADM-04).
#[test]
fn a_change_of_the_payload_threshold_awaits_no_acceptance() {
    let threshold = key("payload.threshold_bytes").unwrap();

    assert_eq!(threshold.spec().acceptance, Acceptance::Never);
}

/// Whether an event appended to the store `appending_store` opens in
/// `p`'s home keeps its content in the payload store.
fn appended_to_payloads(p: &Process) -> bool {
    let new = store::NewEvent {
        kind: record::event::EventKind::UnparsedLine,
        provenance: record::event::Provenance::Unparsed,
        content: serde_json::json!({"line": 1}),
        commitment_key: store::CommitmentKey::from_bytes([7; 32]),
        transcript_timestamp: None,
    };
    let mut store = opened_to_append(p).unwrap();
    let at = store
        .append(store::WriterId::derive(&[7; 32]), &[new])
        .unwrap()[0];

    store.event(at).unwrap().unwrap().payload.is_some()
}

/// What `appending_store` gives in `p`'s home.
fn opened_to_append(p: &Process) -> Result<Store, store::StoreError> {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();

    p.with_context(&DEV, |ctx| appending_store(ctx, &home))
}

#[test]
fn a_store_opened_to_append_has_the_payload_threshold_the_layers_set() {
    let p = Process::new();
    for (configuration, to_payloads) in [("", false), ("payload.threshold_bytes = 1\n", true)] {
        p.configure(configuration);

        assert_eq!(appended_to_payloads(&p), to_payloads, "{configuration:?}");
    }
}

#[test]
fn a_store_that_cannot_be_opened_to_append_says_why() {
    let p = payloads_only();
    let path = p.parinn_home().join("store.db");
    std::fs::write(&path, "").unwrap();
    set_mode(&path, 0o644);

    let refused = opened_to_append(&p).map(drop);

    assert!(
        matches!(refused, Err(store::StoreError::Permissions { mode: 0o644 })),
        "{refused:?}"
    );
}

#[test]
fn a_first_start_and_its_ingest_keep_to_the_payload_threshold() {
    let p = payloads_only();

    ran(&p, &["ingest", "--path", &p.transcript(CLEAN_LINE)]);

    assert_in_payloads(&p, &["certificate_record", "transcript_line"]);
    ran(&p, &["verify"]);
}

#[test]
fn an_act_and_a_tombstone_keep_to_the_payload_threshold_and_their_effect() {
    let p = payloads_only();

    ran(&p, &["quarantine", "add", "--run", "r", "--reason", "x"]);
    ran(&p, &["ingest", "--path", &p.transcript(CLEAN_LINE)]);
    ran(&p, &["risk-acceptance", "record"]);
    ran(&p, &["purge", "--writer", "A1"]);

    assert_in_payloads(&p, &["principal_act", "tombstone"]);
    ran(&p, &["quarantine", "release", "--run", "r"]);
    ran(&p, &["verify"]);
}

#[test]
fn a_recall_and_the_labels_it_assigns_keep_to_the_payload_threshold() {
    let mut p = payloads_only();
    ran(&p, &["ingest", "--path", &p.transcript(CLEAN_LINE)]);
    let expand = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "event_expand", "arguments": {"range": "A1:1-1", "scope": "room"}}});
    p.lines = vec![expand.to_string(), expand.to_string()];

    let served = ran(&p, &["mcp"]);

    assert_eq!(served.matches("atis-latch").count(), 2, "{served}");
    assert_in_payloads(&p, &["recall", "writer_label"]);
}

/// ADM-02: the act that turns capture off has its effect wherever its
/// content is kept, until the one that turns it on again.
#[test]
fn capture_off_and_on_keep_to_the_payload_threshold_and_their_effect() {
    let mut p = payloads_only();
    let start = crate::hook_handlers::tests::session_start(&p, "s1", "startup");
    p.lines = vec![start];
    let observations = |p: &Process| {
        ran(p, &["hook", "SessionStart"]);
        let store = Store::open(&p.parinn_home().join("store.db")).unwrap();
        store.hook_observations().unwrap().len()
    };

    ran(&p, &["uninstall"]);
    assert_in_payloads(&p, &["principal_act"]);
    assert_eq!(observations(&p), 0, "capture is off");

    ran(&p, &["capture", "on"]);
    assert_eq!(observations(&p), 1, "capture is on");
}
