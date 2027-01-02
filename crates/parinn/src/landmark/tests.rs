use ingest::run::RunKey;
use ingest::spans::Start;
use record::id::{Seq, WriterId};

use super::*;
use crate::tests::{DEV, Process};

fn span(closed: bool) -> Span {
    Span {
        run: RunKey {
            agent_id: Some("a\u{1b}\n".to_owned()),
            harness_session: "s".to_owned(),
        },
        writer: WriterId::derive(&[1; 32]),
        from: Seq::FIRST,
        to: Seq::new(3).unwrap(),
        start: Start::UserTurn,
        closed,
    }
}

/// The list of `spans`, each with how many quarantined events it holds,
/// and with no landmark.
fn listed(spans: Vec<(Span, usize)>) -> Listed {
    let of = |(span, quarantined)| SpanListed {
        span,
        quarantined,
        headline: None,
    };
    Listed {
        spans: spans.into_iter().map(of).collect(),
        unread: 0,
        purged: 0,
    }
}

#[test]
fn each_span_is_shown_with_its_range_start_and_state() {
    let writer = WriterId::derive(&[1; 32]);

    let text = shown(&listed(vec![(span(true), 0), (span(false), 0)]), false);

    assert_eq!(
        text,
        format!(
            "<field:4107f4f6> {writer}:1-3 user_turn closed\n\
             <field:4107f4f6> {writer}:1-3 user_turn open\n\
             0 purged transcript lines start and name no span"
        )
    );
    assert_eq!(
        shown(&listed(Vec::new()), false),
        "no span is listed\n0 purged transcript lines start and name no span"
    );
    let purged = Listed {
        purged: 1,
        ..listed(vec![(span(true), 0)])
    };
    assert_eq!(
        shown(&purged, false),
        format!(
            "<field:4107f4f6> {writer}:1-3 user_turn closed\n\
             1 purged transcript line starts and names no span"
        )
    );
    let json: serde_json::Value =
        serde_json::from_str(&shown(&listed(vec![(span(true), 0)]), true)).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"spans": [{
            "run": "<field:4107f4f6>",
            "writer": writer.to_string(),
            "from": format!("{writer}:1"),
            "to": format!("{writer}:3"),
            "start": "user_turn",
            "closed": true,
            "quarantined_events": 0,
        }], "purged_transcript_lines": 0})
    );
}

#[test]
fn a_span_holding_quarantined_events_says_how_many_and_shows_its_run_as_a_hash() {
    let mut named = span(true);
    named.run.agent_id = None;
    let writer = named.writer;
    let list = listed(vec![(named.clone(), 0), (named.clone(), 1), (named, 2)]);

    let text = shown(&list, false);

    assert_eq!(
        text,
        format!(
            "s {writer}:1-3 user_turn closed\n\
             <field:043a7187> {writer}:1-3 user_turn closed, 1 quarantined event\n\
             <field:043a7187> {writer}:1-3 user_turn closed, 2 quarantined events\n\
             0 purged transcript lines start and name no span"
        )
    );
    let json: serde_json::Value = serde_json::from_str(&shown(&list, true)).unwrap();
    let spans: Vec<_> = json["spans"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let held = s["quarantined_events"].as_u64();
            (s["run"].as_str().unwrap(), held)
        })
        .collect();
    let hash = "<field:043a7187>";
    assert_eq!(spans, [("s", Some(0)), (hash, Some(1)), (hash, Some(2))]);
}

/// A headline that says something of everything a landmark holds.
fn full() -> StructuralHeadline {
    StructuralHeadline {
        turns: Some((2, 2)),
        events: vec![("unparsed_line", 1), ("transcript_line", 8)],
        tools: mcp::landmark_list::Names {
            shown: vec![("Edit".to_owned(), 2), ("Bash".to_owned(), 1)],
            left_out: 0,
        },
        files: mcp::landmark_list::Names {
            shown: vec![("src/a.rs".to_owned(), 2), ("b".to_owned(), 1)],
            left_out: 3,
        },
        errors: 2,
        purged: 2,
    }
}

#[test]
fn a_landmark_s_words_say_each_thing_it_holds_and_nothing_it_does_not() {
    assert_eq!(
        in_words(&full()),
        ", turn 2, 1 unparsed_line, 8 transcript_line, 2 errors, 2 purged events, \
         tools: Edit x2 Bash x1, files: src/a.rs b and 3 more"
    );
    assert_eq!(in_words(&StructuralHeadline::default()), "");
    let one = StructuralHeadline {
        errors: 1,
        purged: 1,
        ..StructuralHeadline::default()
    };
    assert_eq!(in_words(&one), ", 1 error, 1 purged event");
}

#[test]
fn a_closed_span_is_listed_with_its_landmark() {
    let mut list = listed(vec![(span(true), 0), (span(false), 0)]);
    list.spans[0].headline = Some(full());

    let text = shown(&list, false);
    let json: serde_json::Value = serde_json::from_str(&shown(&list, true)).unwrap();

    let lines: Vec<_> = text.lines().collect();
    assert!(
        lines[0].ends_with(&format!(" closed{}", in_words(&full()))),
        "{text}"
    );
    assert!(lines[1].ends_with(" open"), "{text}");
    assert_eq!(json["spans"][0]["landmark"], full().to_value());
    assert_eq!(json["spans"][1].get("landmark"), None);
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
fn a_home_with_no_store_fails_the_list_audited_once_and_no_home_is_made_for_it() {
    let process = Process::new();
    let home = process.parinn_home();
    let missing = format!(
        "parinn landmark list: no store at {}\n",
        home.join("store.db").display()
    );
    let _ = std::fs::remove_dir_all(&home);

    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!((code, out.as_str()), (crate::EXIT_FAILURE, ""));
    assert_eq!(err, missing);
    assert!(!home.exists(), "no home is made to count it in");

    process.with_context(&DEV, |ctx| ctx.home().unwrap().create().unwrap());
    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!((code, out.as_str()), (crate::EXIT_FAILURE, ""));
    assert_eq!(err, missing);
    let entries = crate::tests::audited(&process);
    let entries: Vec<_> = entries.iter().map(|e| (&*e.kind, &*e.detail)).collect();
    assert_eq!(entries, [("rejected", "there is no record to list")]);
    let (_, counter) = not_listed();
    assert_eq!(audited_kinds(&process), [("rejected".to_owned(), counter)]);
}

#[test]
fn why_a_record_was_not_listed_reads_as_its_cause_and_keeps_it() {
    let ingest = ReadError::from(IngestError::DeadlinePassed);
    let admin = ReadError::from(AdminError::NoHome);

    for (e, cause) in [
        (ingest, IngestError::DeadlinePassed.to_string()),
        (admin, AdminError::NoHome.to_string()),
    ] {
        assert_eq!(e.to_string(), cause);
        let source = std::error::Error::source(&e).map(ToString::to_string);
        assert_eq!(source, Some(cause));
    }
}

const TYPED: &str = "{\"type\":\"user\",\"sessionId\":\"t\",\"promptSource\":\"sdk\",\"message\":{\"content\":\"hi\"}}\n";

/// A process that ingested `text`, and the device writer of its node.
fn ingested(text: &str) -> (Process, String) {
    let process = Process::new();
    let path = process.transcript(text);
    let (code, _, err) = process.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let device = process.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        let store = store::Store::open(&home.store()).unwrap();
        let node = administration::node::Node::find(&home, &store).unwrap();
        node.device_writer().to_string()
    });

    (process, device)
}

/// What each audit entry of a list says: its kind and counter.
fn audited_kinds(process: &Process) -> Vec<(String, String)> {
    let entries = crate::tests::audited(process).into_iter();
    entries
        .filter(|e| e.operation == "landmark list")
        .map(|e| (e.kind, e.counter.unwrap_or_default()))
        .collect()
}

/// The entry of a list that failed.
fn not_listed() -> (String, String) {
    ("failed".to_owned(), "landmark_list_failed".to_owned())
}

fn database(process: &Process) -> rusqlite::Connection {
    rusqlite::Connection::open(process.parinn_home().join("store.db")).unwrap()
}

/// The writer of the one run `process` ingested.
fn run_writer(process: &Process, device: &str) -> String {
    database(process)
        .query_row(
            "SELECT DISTINCT writer FROM events WHERE writer != ?1",
            [device],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn an_ingested_transcript_s_spans_are_listed() {
    let (process, device) = ingested(TYPED);
    let writer = run_writer(&process, &device);

    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!(code, crate::EXIT_OK, "{err}");
    // With no observation of its harness session's process ancestry, the
    // record does not classify the line `user` (PRV-15).
    assert_eq!(
        out,
        format!(
            "t {writer}:1-1 turn open\n\
             0 purged transcript lines start and name no span\n"
        )
    );
    assert_eq!(err, "");
}

#[test]
fn the_json_flag_lists_an_ingested_transcript_s_spans_as_one_object() {
    let (process, device) = ingested(TYPED);
    let writer = run_writer(&process, &device);

    let (code, out, err) = process.invoke(&["landmark", "list", "--json"], &DEV);

    assert_eq!((code, err.as_str()), (crate::EXIT_OK, ""));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&out).unwrap(),
        serde_json::json!({"spans": [{
            "run": "t",
            "writer": writer,
            "from": format!("{writer}:1"),
            "to": format!("{writer}:1"),
            "start": "turn",
            "closed": false,
            "quarantined_events": 0,
        }], "purged_transcript_lines": 0})
    );
}

#[test]
fn a_quarantine_changes_no_span_and_each_counts_the_events_it_holds() {
    let second = TYPED.replace("hi", "again");
    let (process, device) = ingested(&format!("{TYPED}{second}"));
    let writer = run_writer(&process, &device);
    let range = format!("{writer}:2-2");
    let (code, _, err) = process.invoke(
        &[
            "quarantine",
            "add",
            "--range",
            &range,
            "--reason",
            "poisoned",
        ],
        &DEV,
    );
    assert_eq!(code, crate::EXIT_OK, "{err}");

    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!((code, err.as_str()), (crate::EXIT_OK, ""));
    assert_eq!(
        out,
        format!(
            "t {writer}:1-1 turn closed, turn 1, 1 transcript_line\n\
             <field:e3b98a4d> {writer}:2-2 turn open, 1 quarantined event\n\
             0 purged transcript lines start and name no span\n"
        )
    );
}

#[test]
fn a_quarantine_that_does_not_read_fails_the_list() {
    let (process, _) = ingested(TYPED);
    let (code, _, err) = process.invoke(&["quarantine", "add", "--run", "r"], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    // Only the quarantine reads which run each writer records.
    database(&process)
        .execute("UPDATE ingested_runs SET writer = 'x'", [])
        .unwrap();

    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!((code, out.as_str()), (crate::EXIT_FAILURE, ""), "{err}");
    assert_eq!(
        err,
        "parinn landmark list: the store is corrupt: ingested run writer \"x\"\n"
    );
    assert_eq!(audited_kinds(&process), [not_listed()]);
}

#[test]
fn a_span_s_event_the_quarantine_cannot_read_fails_its_count() {
    let (process, device) = ingested(TYPED);
    let (code, _, err) = process.invoke(&["quarantine", "add", "--run", "r"], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let mut read = span(true);
    read.writer = WriterId::parse(&run_writer(&process, &device)).unwrap();

    process.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        let store = Store::open(&home.store()).unwrap();
        let node = Node::find(&home, &store).unwrap();
        let quarantine = Quarantine::load(&store, node.personal_room()).unwrap();
        assert_eq!(quarantined(&read, &quarantine, &|| false).unwrap(), 0);

        database(&process)
            .execute("UPDATE events SET provenance = 'x'", [])
            .unwrap();
        assert!(quarantined(&read, &quarantine, &|| false).is_err());
    });
}

#[test]
fn a_purged_line_s_lost_marks_are_said() {
    // One line that parses and one that does not: a purge erases both.
    let (process, device) = ingested(&format!("{TYPED}x\n"));
    database(&process)
        .execute(
            "UPDATE events SET content = NULL, commitment_key = NULL WHERE writer != ?1",
            [device],
        )
        .unwrap();

    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!(code, crate::EXIT_OK, "{err}");
    assert_eq!(
        out,
        "no span is listed\n2 purged transcript lines start and name no span\n"
    );
    assert_eq!(err, "");
}

/// A node whose device seat holds a run end that does not read.
fn with_unread_end() -> Process {
    let (process, _) = ingested("x\n");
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

    process
}

/// What the list says of one run end that does not read.
const ONE_UNREAD: &str =
    "parinn landmark list: 1 recorded run ends do not read and close no span\n";

#[test]
fn a_run_end_that_does_not_read_is_reported_and_counted() {
    let process = with_unread_end();

    let (code, _, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!(code, crate::EXIT_OK, "{err}");
    assert_eq!(err, ONE_UNREAD);
    let counted: Vec<_> = crate::tests::audited(&process)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("run_end_unread"))
        .collect();
    assert_eq!(counted.len(), 1, "{counted:?}");
    assert_eq!(counted[0].operation, "landmark list");
    assert_eq!(counted[0].kind, "dropped");
}

/// Whether `err` is `before`, that the audit log of `process` took no
/// entry of `what`, for a reason the OS words, and `after`.
#[track_caller]
fn assert_unaudited(process: &Process, err: &str, (before, what, after): (&str, &str, &str)) {
    let audit = process.parinn_home().join("audit");
    let head = format!(
        "{before}parinn landmark list: audit {what}: {}: ",
        audit.display()
    );
    let why = err
        .strip_prefix(&*head)
        .and_then(|rest| rest.strip_suffix(after));
    assert!(
        why.is_some_and(|w| !w.trim_end().is_empty() && !w.trim_end().contains('\n')),
        "{err}"
    );
}

/// Leaves the audit log of `process` no directory to append to.
fn close_audit(process: &Process) {
    let audit = process.parinn_home().join("audit");
    std::fs::remove_dir_all(&audit).unwrap();
    std::fs::write(&audit, "").unwrap();
    crate::tests::set_mode(&audit, 0o600);
}

#[test]
fn the_list_is_still_printed_when_the_audit_log_takes_no_entry() {
    let process = with_unread_end();
    close_audit(&process);

    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!(code, crate::EXIT_OK, "{err}");
    assert_eq!(
        out, "no span is listed\n0 purged transcript lines start and name no span\n",
        "{err}"
    );
    assert_unaudited(&process, &err, ("", "an unread run end", ONE_UNREAD));
}

#[test]
fn a_node_whose_seats_are_gone_fails_the_list() {
    let (process, _) = ingested("x\n");
    database(&process).execute("DELETE FROM seats", []).unwrap();

    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!((code, out.as_str()), (crate::EXIT_FAILURE, ""), "{err}");
    assert_eq!(
        err,
        "parinn landmark list: the home holds a device key but the store no device seat it certified\n"
    );
    assert_eq!(audited_kinds(&process), [not_listed()]);
}

#[test]
fn a_newer_store_is_refused_saying_why_and_audited_by_its_refusal_alone() {
    let (process, _) = ingested("x\n");

    database(&process)
        .execute(
            "UPDATE meta SET value = '9' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
    let (code, _, err) = process.invoke(&["landmark", "list"], &DEV);
    assert_eq!(code, crate::EXIT_INTEGRITY);
    assert_eq!(
        err,
        format!(
            "parinn landmark list: the store is schema version 9, newer than this parinn's {}\n",
            store::SCHEMA_VERSION
        )
    );
    let counters: Vec<_> = audited_kinds(&process).into_iter().map(|k| k.1).collect();
    assert_eq!(counters, ["store_format_refused"]);
}

#[test]
fn a_loose_home_fails_the_list_saying_why() {
    let (process, _) = ingested("x\n");

    crate::tests::set_mode(&process.parinn_home(), 0o777);
    let (code, _, err) = process.invoke(&["landmark", "list"], &DEV);
    assert_eq!(code, crate::EXIT_FAILURE);
    assert_eq!(
        err,
        format!(
            "parinn landmark list: {}: mode 0777 lets other OS users in; the home wants \
             owner-only permissions\n",
            process.parinn_home().display()
        )
    );
}

#[test]
fn a_run_s_log_that_does_not_read_fails_the_list() {
    let (process, device) = ingested("x\n");
    database(&process)
        .execute(
            "UPDATE events SET provenance = 'x' WHERE writer != ?1",
            [device.clone()],
        )
        .unwrap();

    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!(code, crate::EXIT_FAILURE, "{out}");
    let writer = run_writer(&process, &device);
    assert_eq!(
        err,
        format!("parinn landmark list: the stored event {writer}:1 is corrupt: provenance\n")
    );
    assert_eq!(audited_kinds(&process), [not_listed()]);
    let entries = crate::tests::audited(&process);
    let entry = entries.iter().find(|e| e.operation == "landmark list");
    assert_eq!(
        entry.unwrap().detail,
        "the record could not be read and no span is listed"
    );
}

#[test]
fn a_store_that_does_not_open_fails_the_list_and_is_audited_once() {
    let (process, _) = ingested("x\n");
    let store = process.parinn_home().join("store.db");
    for file in ["store.db-wal", "store.db-shm"] {
        let _ = std::fs::remove_file(store.with_file_name(file));
    }
    std::fs::write(&store, "no database".repeat(100)).unwrap();

    let (code, out, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!((code, out.as_str()), (crate::EXIT_FAILURE, ""));
    assert_eq!(
        err,
        "parinn landmark list: the store: file is not a database\n"
    );
    assert_eq!(audited_kinds(&process), [not_listed()]);
}

#[test]
fn a_failed_list_the_audit_log_takes_no_entry_of_says_so() {
    let (process, _) = ingested("x\n");
    database(&process).execute("DELETE FROM seats", []).unwrap();
    close_audit(&process);

    let (code, _, err) = process.invoke(&["landmark", "list"], &DEV);

    assert_eq!(code, crate::EXIT_FAILURE);
    let failed = "parinn landmark list: the home holds a device key but the store no device seat it certified\n";
    assert_unaudited(&process, &err, (failed, "the failed list", "\n"));
}

/// A deadline that has passed once asked more than `checks` times.
fn passing_after(checks: usize) -> impl Fn() -> bool {
    let left = std::cell::Cell::new(checks);
    move || left.replace(left.get().saturating_sub(1)) == 0
}

#[test]
fn a_listing_whose_deadline_passes_prints_no_span_and_is_audited_once() {
    let (process, _) = ingested(TYPED);
    let run = |passed: &dyn Fn() -> bool| run_until(&process, passed);
    let timed_out = || {
        let entries = crate::tests::audited(&process).into_iter();
        entries
            .filter(|e| e.counter.as_deref() == Some("landmark_list_timed_out"))
            .map(|e| (e.kind, e.operation))
            .collect::<Vec<_>>()
    };

    // One before the device seat's page and one past its end, two in each
    // of the two reads of the run's log, and one for the one span.
    for checks in 0..7 {
        let (code, out, err) = run(&passing_after(checks));

        assert_eq!((code, out.as_str()), (crate::EXIT_FAILURE, ""), "{checks}");
        assert_eq!(
            err,
            "parinn landmark list: the deadline passed before all of it was read\n"
        );
        let entry = ("timed-out".to_owned(), "landmark list".to_owned());
        assert_eq!(timed_out(), vec![entry; checks + 1], "one for each");
    }
    let (code, out, err) = run(&passing_after(7));
    assert_eq!((code, err.as_str()), (crate::EXIT_OK, ""));
    assert!(out.contains("1-1 turn open"), "{out}");
    assert_eq!(timed_out().len(), 7, "none for a list in time");
    assert_eq!(audited_kinds(&process).len(), 7, "nor any other");
}

/// What the list says of the store of `process`, read until `passed`.
fn run_until(process: &Process, passed: &dyn Fn() -> bool) -> (u8, String, String) {
    process.with_context(&DEV, |ctx| {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = list(false, ctx, passed, &mut out, &mut err);
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (code, text(out), text(err))
    })
}

#[test]
fn a_timed_out_listing_the_audit_log_takes_no_entry_of_says_so() {
    let (process, _) = ingested(TYPED);
    close_audit(&process);

    let (code, out, err) = run_until(&process, &|| true);

    assert_eq!((code, out.as_str()), (crate::EXIT_FAILURE, ""));
    let passed = "parinn landmark list: the deadline passed before all of it was read\n";
    assert_unaudited(&process, &err, (passed, "the timed-out list", "\n"));
}

#[test]
fn a_long_span_s_quarantined_events_are_counted_only_until_the_deadline() {
    let (process, device) = ingested(TYPED);
    let writer = run_writer(&process, &device);
    let range = format!("{writer}:1-1");
    let (code, _, err) = process.invoke(&["quarantine", "add", "--range", &range], &DEV);
    assert_eq!(code, crate::EXIT_OK, "{err}");
    let long = Span {
        writer: WriterId::parse(&writer).unwrap(),
        to: Seq::new(600).unwrap(),
        ..span(true)
    };

    process.with_context(&DEV, |ctx| {
        let home = ctx.home().unwrap();
        let store = Store::open(&home.store()).unwrap();
        let node = Node::find(&home, &store).unwrap();
        let quarantine = Quarantine::load(&store, node.personal_room()).unwrap();

        for checks in 0..3 {
            let cut = quarantined(&long, &quarantine, &passing_after(checks));
            assert!(
                matches!(cut, Err(ReadError::Ingest(IngestError::DeadlinePassed))),
                "{checks}"
            );
        }
        let held = quarantined(&long, &quarantine, &passing_after(3));
        assert_eq!(held.unwrap(), 1);
    });
}
