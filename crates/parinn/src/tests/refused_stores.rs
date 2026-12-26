//! The parinn tests of a store of an older schema version: whatever
//! opens it refuses it, says so, audits and counts it, and changes
//! nothing in it (ADM-05).

use super::part4::store_sql;
use super::*;

/// What a refusal of a store of schema version 0 says.
const SAID: &str = "the store is schema version 0, older than this parinn's 1";

/// A process whose home holds a store of schema version 0, and the bytes
/// of that store.
fn with_an_older_store() -> (Process, Vec<u8>) {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript(CLEAN_LINE)], &DEV);
    store_sql(
        &p,
        "PRAGMA journal_mode = DELETE; UPDATE meta SET value = '0' WHERE key = 'schema_version'",
    );
    let bytes = stored(&p);

    (p, bytes)
}

/// The bytes of the store in `p`'s home.
fn stored(p: &Process) -> Vec<u8> {
    std::fs::read(p.parinn_home().join("store.db")).unwrap()
}

/// The operation of each refusal of a store in `p`'s audit log.
fn refusals(p: &Process) -> Vec<String> {
    audited(p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("store_format_refused"))
        .map(|e| e.operation)
        .collect()
}

#[test]
fn every_command_that_opens_an_older_store_refuses_it_audited_once_and_leaves_it_unchanged() {
    let (p, before) = with_an_older_store();
    let transcript = p.transcript(CLEAN_LINE);
    let address = format!("{}:1", store::WriterId::derive(&[7; 32]));
    let range = format!("{address}-1");
    let room = store::RoomId::derive(&[7; 32], &[7; 16]).to_string();
    let copy = p.dir.path().join("copy").display().to_string();
    let commands: [(&[&str], u8, &str); 29] = [
        (&["status"], EXIT_INTEGRITY, "status"),
        (&["verify"], EXIT_INTEGRITY, "verify"),
        (&["rebuild"], EXIT_INTEGRITY, "rebuild"),
        (&["doctor"], EXIT_INTEGRITY, "doctor"),
        (
            &["backup", "create", &copy],
            EXIT_INTEGRITY,
            "backup create",
        ),
        (&["backup", "restore", &copy], EXIT_FAILURE, "start"),
        (&["ingest", "--path", &transcript], EXIT_FAILURE, "start"),
        (&["mcp"], EXIT_FAILURE, "start"),
        (&["event", "search", "words"], EXIT_FAILURE, "start"),
        (&["event", "expand", &range], EXIT_FAILURE, "start"),
        (&["quarantine", "list"], EXIT_FAILURE, "start"),
        (&["quarantine", "add", "--run", "r"], EXIT_FAILURE, "start"),
        (
            &["quarantine", "release", "--run", "r"],
            EXIT_FAILURE,
            "start",
        ),
        (&["counter", "ack"], EXIT_FAILURE, "start"),
        (&["configuration", "accept"], EXIT_FAILURE, "start"),
        (&["risk-acceptance", "record"], EXIT_FAILURE, "start"),
        (&["risk-acceptance", "withdraw"], EXIT_FAILURE, "start"),
        (&["pin", "add", "text"], EXIT_FAILURE, "start"),
        (&["pin", "edit", &address, "text"], EXIT_FAILURE, "start"),
        (&["pin", "unpin", &address], EXIT_FAILURE, "start"),
        (&["pin", "list"], EXIT_FAILURE, "start"),
        (&["intent", "set", &room, "text"], EXIT_FAILURE, "start"),
        (&["room", "create", "title"], EXIT_FAILURE, "start"),
        (&["run", "join", "s1", &room], EXIT_FAILURE, "start"),
        (&["purge", "--range", &range], EXIT_FAILURE, "start"),
        (&["repository", "bind"], EXIT_FAILURE, "start"),
        (&["uninstall"], EXIT_FAILURE, "start"),
        (
            &["risk-acceptance", "show"],
            EXIT_FAILURE,
            "risk-acceptance show",
        ),
        (&["repository", "show"], EXIT_FAILURE, "repository show"),
    ];
    let mut operations = Vec::new();

    for (args, expected, operation) in commands {
        let (code, _, err) = p.invoke(args, &DEV);
        operations.push(operation);

        assert_eq!(code, expected, "{args:?}: {err}");
        assert!(err.contains(SAID), "{args:?}: {err}");
        assert_eq!(refusals(&p), operations, "{args:?}");
    }
    assert_eq!(stored(&p), before);
    assert!(!Path::new(&copy).exists(), "no backup is written");
}

#[test]
fn a_hook_handler_refuses_an_older_store_audited_and_answers_empty() {
    let (mut p, before) = with_an_older_store();
    p.lines = vec![crate::hook_handlers::tests::session_start(
        &p, "s1", "startup",
    )];

    let ran = p.invoke(&["hook", "SessionStart"], &DEV);

    assert_eq!(ran, (EXIT_OK, String::new(), String::new()));
    assert_eq!(refusals(&p), ["hook SessionStart"]);
    assert!(
        audited(&p)
            .iter()
            .any(|e| e.detail == "store could not be opened"),
        "the hook's own failure is counted too"
    );
    assert_eq!(stored(&p), before);
}
