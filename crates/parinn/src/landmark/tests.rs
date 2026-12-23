use ingest::run::RunKey;
use ingest::spans::Start;
use record::id::{Seq, WriterId};

use super::*;
use crate::tests::{DEV, Process};

fn span(closed: bool) -> Span {
    Span {
        run: RunKey {
            agent_id: Some("a\u{1b}".to_owned()),
            harness_session: "s".to_owned(),
        },
        writer: WriterId::derive(&[1; 32]),
        from: Seq::FIRST,
        to: Seq::new(3).unwrap(),
        start: Start::UserTurn,
        closed,
    }
}

#[test]
fn each_span_is_shown_with_its_range_start_and_state() {
    let writer = WriterId::derive(&[1; 32]);

    let text = shown(&[span(true), span(false)], false);

    assert!(!text.contains('\u{1b}'), "{text}");
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines[0].ends_with(&format!("{writer}:1-3 user_turn closed")),
        "{text}"
    );
    assert!(lines[1].ends_with("user_turn open"), "{text}");
    assert_eq!(shown(&[], false), "no span is recorded");
    let json: serde_json::Value = serde_json::from_str(&shown(&[span(true)], true)).unwrap();
    assert_eq!(json["spans"][0]["run"], "s/a\u{1b}");
    assert_eq!(json["spans"][0]["writer"], writer.to_string());
    assert_eq!(json["spans"][0]["start"], "user_turn");
    assert_eq!(json["spans"][0]["from"], format!("{writer}:1"));
    assert_eq!(json["spans"][0]["to"], format!("{writer}:3"));
    assert_eq!(json["spans"][0]["closed"], true);
}

#[test]
fn a_wrong_command_line_is_a_usage_error_and_no_store_a_failure() {
    for (args, want) in [
        (&["landmark"][..], crate::EXIT_USAGE),
        (&["landmark", "show"][..], crate::EXIT_USAGE),
        (&["landmark", "list", "--all"][..], crate::EXIT_USAGE),
        (&["landmark", "list"][..], crate::EXIT_FAILURE),
    ] {
        let (code, out, err) = Process::new().invoke(args, &DEV);

        assert_eq!((code, out.as_str()), (want, ""), "{args:?}: {err}");
        assert!(err.starts_with("parinn landmark"), "{args:?}: {err}");
    }
}

#[test]
fn an_ingested_transcript_s_spans_are_listed() {
    let process = Process::new();
    let path = process.transcript(
        "{\"type\":\"user\",\"sessionId\":\"t\",\"promptSource\":\"sdk\",\"message\":{\"content\":\"hi\"}}\n",
    );
    let (code, _, err) = process.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");

    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!(code, crate::EXIT_OK, "{err}");
    // With no observation of its harness session's process ancestry, the
    // record does not call the line the user's (PRV-15).
    assert!(out.ends_with("tool_turn open\n"), "{out}");
}

#[test]
fn a_run_end_that_does_not_read_is_reported_and_no_device_key_fails() {
    let process = Process::new();
    let path = process.transcript("x\n");
    let (code, _, err) = process.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    process.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        let mut store = store::Store::open(&home.store()).unwrap();
        let node = administration::node::Node::find(&home, &store).unwrap();
        let unread = store::NewEvent {
            kind: record::event::EventKind::RunEnd,
            provenance: record::event::Provenance::Structural,
            content: serde_json::json!({}),
            commitment_key: record::commitment::CommitmentKey::from_bytes([1; 32]),
            transcript_timestamp: None,
        };
        store.append(node.device_writer(), &[unread]).unwrap();
    });

    let (code, _, err) = process.invoke(&["landmark", "list"], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    assert!(err.contains("1 recorded run ends do not read"), "{err}");
    let counted: Vec<_> = crate::tests::audited(&process)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("run_end_unread"))
        .collect();
    assert_eq!(counted.len(), 1, "{counted:?}");
    assert_eq!(counted[0].operation, "landmark list");

    // The list is still printed when the audit log takes no entry (I9).
    let audit = process.parinn_home().join("audit");
    std::fs::remove_dir_all(&audit).unwrap();
    std::fs::write(&audit, "").unwrap();
    crate::tests::set_mode(&audit, 0o600);
    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    assert!(!out.is_empty(), "{err}");
    std::fs::remove_file(&audit).unwrap();

    rusqlite::Connection::open(process.parinn_home().join("store.db"))
        .unwrap()
        .execute("DELETE FROM seats", [])
        .unwrap();
    let (code, _, err) = process.invoke(&["landmark", "list"], &DEV);
    assert_eq!(code, crate::EXIT_FAILURE);
    assert!(err.starts_with("parinn landmark list: "), "{err}");
}

#[test]
fn a_newer_store_or_a_loose_home_fails_saying_why() {
    let process = Process::new();
    let path = process.transcript("x\n");
    let (code, _, err) = process.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");

    rusqlite::Connection::open(process.parinn_home().join("store.db"))
        .unwrap()
        .execute(
            "UPDATE meta SET value = '9' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
    let (code, _, err) = process.invoke(&["landmark", "list"], &DEV);
    assert_eq!(code, crate::EXIT_INTEGRITY);
    assert!(err.contains("newer than this parinn's"), "{err}");

    crate::tests::set_mode(&process.parinn_home(), 0o777);
    let (code, _, err) = process.invoke(&["landmark", "list"], &DEV);
    assert_eq!(code, crate::EXIT_FAILURE);
    assert!(err.starts_with("parinn landmark list: "), "{err}");
}

#[test]
fn a_run_s_log_that_does_not_read_fails_the_list() {
    let process = Process::new();
    let path = process.transcript("x\n");
    let (code, _, err) = process.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let device = process.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        let store = store::Store::open(&home.store()).unwrap();
        let node = administration::node::Node::find(&home, &store).unwrap();
        node.device_writer().to_string()
    });
    rusqlite::Connection::open(process.parinn_home().join("store.db"))
        .unwrap()
        .execute(
            "UPDATE events SET provenance = 'x' WHERE writer != ?1",
            [device],
        )
        .unwrap();

    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!(code, crate::EXIT_FAILURE, "{out}");
    assert!(err.starts_with("parinn landmark list: "), "{err}");
}
