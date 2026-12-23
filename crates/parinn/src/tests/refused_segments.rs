//! The parinn tests of segments of an unsupported format version
//! (REC-21).

use super::*;

/// Runs `statement` on the store in `p`'s home.
fn store_sql(p: &Process, statement: &str) {
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .execute_batch(statement)
        .unwrap();
}

#[test]
fn rebuild_and_ingest_leave_an_unsupported_segment_as_it_is() {
    let p = Process::new();
    let transcript = p.transcript(CLEAN_LINE);
    p.invoke(&["ingest", "--path", &transcript], &DEV);
    store_sql(
        &p,
        "UPDATE segments SET format_version = 99 WHERE writer IN \
         (SELECT writer FROM events WHERE kind = 'transcript_line')",
    );
    let store = Store::open(&p.parinn_home().join("store.db")).unwrap();
    let segments = store.unsupported_segments().unwrap();

    let (code, _, err) = p.invoke(&["rebuild"], &DEV);
    assert_eq!(code, 0, "{err}");
    assert!(
        err.contains(&format!("parinn rebuild: left out {}", segments[0])),
        "{err}"
    );
    p.invoke(&["ingest", "--path", &transcript], &DEV);
    p.invoke(&["ingest", "--path", &transcript], &DEV);

    assert_eq!(store.unsupported_segments().unwrap(), segments);
    let refusals: i64 = rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM events WHERE kind = 'segment_refusal'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(refusals, 1, "recorded once");
}

/// A process whose store holds one transcript segment of format version
/// 99.
fn with_unsupported_segment() -> Process {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript(CLEAN_LINE)], &DEV);
    store_sql(
        &p,
        "UPDATE segments SET format_version = 99 WHERE writer IN \
         (SELECT writer FROM events WHERE kind = 'transcript_line')",
    );
    p
}

#[test]
fn verify_names_what_it_cannot_audit_or_record_of_a_refused_segment() {
    let p = with_unsupported_segment();
    let audit_dir = p.parinn_home().join("audit");
    // No audit directory yet when nothing was audited.
    let _ = std::fs::remove_dir_all(&audit_dir);
    std::fs::write(&audit_dir, "").unwrap();
    set_mode(&audit_dir, 0o600);
    std::fs::remove_file(p.parinn_home().join("keys/device.key")).unwrap();

    let (code, _, err) = p.invoke(&["verify"], &DEV);

    assert_ne!(code, 0, "{err}");
    assert!(err.contains("parinn verify: audit the refusal: "), "{err}");
    assert!(err.contains("parinn verify: record the refusal: "), "{err}");
}

#[test]
fn verify_fails_on_a_segment_row_that_does_not_parse() {
    let p = with_unsupported_segment();
    store_sql(&p, "UPDATE segments SET format_version = -1");

    let (code, _, err) = p.invoke(&["verify"], &DEV);

    assert_ne!(code, 0, "{err}");
    assert!(err.contains("the store is corrupt"), "{err}");
}

/// A process whose store holds a transcript segment of format version
/// 99, and a second when `device_too` names the device seat's segments.
fn unsupported(device_too: bool) -> Process {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript(CLEAN_LINE)], &DEV);
    let which = if device_too {
        "1"
    } else {
        "writer IN (SELECT writer FROM events WHERE kind = 'transcript_line')"
    };
    store_sql(
        &p,
        &format!("UPDATE segments SET format_version = 99 WHERE {which}"),
    );
    p
}

#[test]
fn a_hook_handler_records_a_refusal() {
    let mut p = unsupported(false);
    p.lines = vec![r#"{"session_id":"s","transcript_path":"/w/t.jsonl","cwd":"/w","hook_event_name":"SessionStart","source":"startup"}"#.to_owned()];

    assert_eq!(p.invoke(&["hook", "SessionStart"], &DEV).0, EXIT_OK);

    let refusals: i64 = rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM events WHERE kind = 'segment_refusal'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(refusals, 1);
}

#[test]
fn a_hook_handler_that_cannot_record_a_refusal_audits_it() {
    let mut p = unsupported(true);
    p.lines = vec![r#"{"session_id":"s","transcript_path":"/w/t.jsonl","cwd":"/w","hook_event_name":"SessionStart","source":"startup"}"#.to_owned()];

    assert_eq!(p.invoke(&["hook", "SessionStart"], &DEV).0, EXIT_OK);

    assert!(
        audited(&p)
            .iter()
            .any(|e| e.detail == "a segment refusal could not be recorded")
    );
}
