//! The parinn tests of segments of an unsupported format version
//! (REC-21).

use super::*;

/// What a harness session's start hands its hook handler.
const START: &str = r#"{"session_id":"s","transcript_path":"/w/t.jsonl","cwd":"/w","hook_event_name":"SessionStart","source":"startup"}"#;

/// Runs `statement` on the store in `p`'s home.
fn store_sql(p: &Process, statement: &str) {
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .execute_batch(statement)
        .unwrap();
}

/// How many segment refusals `p`'s record holds, and how many of them
/// keep their content in the payload store.
fn refusals(p: &Process) -> (i64, i64) {
    rusqlite::Connection::open(p.parinn_home().join("store.db"))
        .unwrap()
        .query_row(
            "SELECT count(*), count(payload) FROM events WHERE kind = 'segment_refusal'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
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
    assert_eq!(refusals(&p), (1, 0), "recorded once");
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
    p.lines = vec![START.to_owned()];

    assert_eq!(p.invoke(&["hook", "SessionStart"], &DEV).0, EXIT_OK);

    assert_eq!(refusals(&p), (1, 0));
}

/// REC-09: whichever command finds the segment first, its refusal keeps to
/// the payload threshold, and no later one records it again.
#[test]
fn a_refusal_in_the_payload_store_is_recorded_once() {
    let commands = [
        (&["hook", "SessionStart"][..], EXIT_OK),
        (&["verify"], EXIT_INTEGRITY),
        (&["ingest", "--all"], EXIT_OK),
    ];
    for (first, ends) in commands {
        let mut p = unsupported(false);
        p.configure("payload.threshold_bytes = 1\n");
        p.lines = vec![START.to_owned()];

        let (code, out, err) = p.invoke(first, &DEV);
        assert_eq!(
            (code, refusals(&p)),
            (ends, (1, 1)),
            "{first:?}: {out} {err}"
        );
        for (later, ends) in commands {
            let (code, _, err) = p.invoke(later, &DEV);
            assert_eq!(code, ends, "{later:?} after {first:?}: {err}");
        }

        assert_eq!(refusals(&p), (1, 1), "after {first:?}");
    }
}

#[test]
fn a_hook_handler_that_cannot_record_a_refusal_audits_it() {
    let mut p = unsupported(true);
    p.lines = vec![START.to_owned()];

    assert_eq!(p.invoke(&["hook", "SessionStart"], &DEV).0, EXIT_OK);

    assert!(
        audited(&p)
            .iter()
            .any(|e| e.detail == "a segment refusal could not be recorded")
    );
}
