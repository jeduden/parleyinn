use super::*;
use crate::settings::tests::ctx_of;
use crate::tests::{DEV, Process, audited};
use administration::home::Home;
use mcp::{Note, Unread};
use record::id::WriterId;

fn entries(p: &Process, notes: &[Note]) -> Vec<(String, Option<String>, String, String)> {
    audit_notes(&ctx_of(p), notes);

    audited(p)
        .into_iter()
        .map(|e| (e.kind, e.counter, e.operation, e.detail))
        .collect()
}

#[test]
fn a_call_cut_at_its_cap_is_counted_as_truncated() {
    let p = Process::new();

    let got = entries(&p, &[Note::Truncated("event_expand")]);

    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, "truncated");
    assert_eq!(got[0].1.as_deref(), Some("recall_truncated"));
    assert_eq!(got[0].2, "event_expand");
}

#[test]
fn a_recall_that_extends_past_the_run_is_logged_without_a_counter() {
    let p = Process::new();

    let got = entries(
        &p,
        &[
            Note::Extended {
                tool: "event_search",
                scope: "room",
            },
            Note::Extended {
                tool: "event_get",
                scope: "rooms",
            },
        ],
    );

    assert_eq!(got.len(), 2);
    assert!(
        got.iter()
            .all(|e| e.0 == "recall_extended" && e.1.is_none())
    );
    assert!(got[0].3.ends_with("to a room the run has a seat in"));
    assert!(got[1].3.ends_with("to every room the run has a seat in"));
    assert_eq!(got[0].2, "event_search");
}

#[test]
fn an_unrecorded_recall_and_a_redacted_argument_are_counted() {
    let p = Process::new();

    let got = entries(
        &p,
        &[
            Note::NotRecorded("stat_list"),
            Note::Redacted("aws_access_key".to_owned()),
            Note::RedactionLimited,
        ],
    );

    assert_eq!(got[0].0, "dropped");
    assert_eq!(got[0].1.as_deref(), Some("recall_not_recorded"));
    assert_eq!(got[1].0, "redacted");
    assert_eq!(got[1].1.as_deref(), Some("redactions"));
    assert!(got[1].3.ends_with(" aws_access_key"), "{}", got[1].3);
    assert_eq!(got[2].0, "dropped");
    assert_eq!(got[2].1.as_deref(), Some("redaction_scan_limited"));
}

#[test]
fn a_call_refused_for_its_scope_a_gap_or_an_unread_record_is_counted_as_refused() {
    let p = Process::new();

    let got = entries(
        &p,
        &[
            Note::ScopeRefused("event_get"),
            Note::RecordGap("event_expand"),
            Note::LabelsFailed {
                tool: "event_get",
                cause: "store failed".to_owned(),
            },
            failed("stat_list", Unread::Record),
        ],
    );

    assert_eq!(got.len(), 4);
    assert!(got.iter().all(|e| e.3.starts_with("a call was refused: ")));
    assert_eq!(got[0].0, "rejected");
    assert_eq!(got[0].1.as_deref(), Some("recall_refused"));
    assert_eq!(got[0].2, "event_get");
    assert_eq!(got[1].0, "failed");
    assert_eq!(got[1].1.as_deref(), Some("recall_refused"));
    assert_eq!(got[1].2, "event_expand");
    assert_eq!(got[2].0, "failed");
    assert_eq!(got[2].1.as_deref(), Some("recall_refused"));
    assert_eq!(got[2].2, "event_get");
    assert_eq!(got[3].0, "failed");
    assert_eq!(got[3].1.as_deref(), Some("recall_refused"));
    assert_eq!(got[3].2, "stat_list");
}

/// The note of a call of `tool` that could not read `what`.
fn failed(tool: &'static str, what: Unread) -> Note {
    let cause = "the payload of w:3: no such file".to_owned();

    Note::Unread { tool, what, cause }
}

#[test]
fn a_failed_read_is_counted_as_refused_and_its_detail_says_what_failed() {
    let p = Process::new();

    let got = entries(
        &p,
        &[
            failed("event_search", Unread::SearchIndex),
            failed("event_get", Unread::QuarantineSet),
            failed("stat_list", Unread::Record),
            failed("event_expand", Unread::RecordAtAddress),
            failed("landmark_list", Unread::LandmarksInTime),
        ],
    );

    let said: Vec<(&str, &str)> = got.iter().map(|e| (e.2.as_str(), e.3.as_str())).collect();
    assert_eq!(
        said,
        [
            (
                "event_search",
                "a call was refused: the search index could not be read"
            ),
            (
                "event_get",
                "a call was refused: the quarantine set could not be read"
            ),
            (
                "stat_list",
                "a call was refused: the record could not be read"
            ),
            (
                "event_expand",
                "a call was refused: the record could not be read"
            ),
            (
                "landmark_list",
                "a call was refused: the landmarks were not read in time"
            ),
        ]
    );
    for (i, entry) in got.iter().enumerate() {
        assert_eq!(entry.0, if i == 4 { "timed-out" } else { "failed" });
        assert_eq!(entry.1.as_deref(), Some("recall_refused"));
    }
}

/// The search was served, so no recall was refused.
#[test]
fn a_hit_a_search_left_out_is_dropped_under_a_counter_of_its_own() {
    let p = Process::new();
    let tool = "event_search";
    let cause = "the stored event w:3 is corrupt: kind".to_owned();

    let got = entries(&p, &[Note::HitLeftOut { tool, cause }]);

    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, "dropped");
    assert_eq!(got[0].1.as_deref(), Some("recall_hit_left_out"));
    assert_eq!(got[0].2, "event_search");
    assert_eq!(
        got[0].3,
        "a search left out an event whose trust level or quarantine could not be derived"
    );
}

/// I6: one entry stands for the joins a call passed over, with their
/// number; no entry stands for none.
#[test]
fn joins_a_recall_passed_over_are_counted_each_in_one_entry() {
    let p = Process::new();
    let at = |n| record::id::Address::new(WriterId::derive(&[n; 32]), record::id::Seq::FIRST);
    let tool = "stat_list";
    let joins = [NoRunSeat::Unasked(at(1)), NoRunSeat::Uncertified(at(2))].into();
    let none = BTreeSet::new();

    let notes = [
        Note::JoinsLeftOut { tool, joins },
        Note::JoinsLeftOut { tool, joins: none },
    ];
    let got = entries(&p, &notes);

    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, "rejected");
    assert_eq!(got[0].1.as_deref(), Some("recall_join_left_out"));
    assert_eq!(got[0].2, tool);
    assert_eq!(
        got[0].3,
        "2 joins that rest on no ask of this node's principal that covers their run and room, or whose seat this node's device key did not certify as a run seat, so recall leaves those seats out"
    );
    assert_eq!(audited(&p)[0].cases, Some(2));
}

/// At a terminal a verb is the principal's own reading: what it came to
/// leaves no entry but for a failure.
#[test]
fn at_a_terminal_a_verb_audits_its_failures_alone() {
    let (tool, cause) = ("event_expand", "the store: gone".to_owned());
    let failures = vec![
        failed(tool, Unread::Record),
        Note::RecordGap(tool),
        Note::LabelsFailed {
            tool,
            cause: cause.clone(),
        },
        Note::HitLeftOut { tool, cause },
    ];
    let others = vec![
        Note::Truncated(tool),
        Note::Extended {
            tool,
            scope: "room",
        },
        Note::NotRecorded(tool),
        Note::ScopeRefused(tool),
        Note::Redacted("aws_access_key".to_owned()),
        Note::RedactionLimited,
    ];
    let kept = ["failed", "failed", "failed", "dropped"];
    let all = failures.len() + others.len();
    let notes = [others, failures].concat();
    for (terminal, want) in [(true, kept.len()), (false, all)] {
        let p = Process::new();
        let ctx = Context {
            terminal,
            ..ctx_of(&p)
        };

        audit_verb_notes(&ctx, notes.clone());

        let kinds: Vec<String> = audited(&p).into_iter().map(|e| e.kind).collect();
        assert_eq!(kinds.len(), want, "{terminal}: {kinds:?}");
        assert!(kinds.ends_with(&kept.map(str::to_owned)), "{kinds:?}");
    }
}

#[test]
fn a_pin_candidate_refused_or_unrecorded_is_counted_under_its_own_counter() {
    let p = Process::new();

    let got = entries(
        &p,
        &[
            Note::PinCandidateRefused("text too long"),
            Note::PinCandidateNotRecorded,
        ],
    );

    assert_eq!(got.len(), 2);
    assert_eq!(got[0].0, "rejected");
    assert_eq!(got[1].0, "failed");
    for entry in &got {
        assert_eq!(entry.1.as_deref(), Some("pin_candidate_refused"));
        assert_eq!(entry.2, "pin_candidate_propose");
    }
}

#[test]
fn a_join_request_that_gets_no_seat_is_counted_as_a_refused_join() {
    let p = Process::new();

    let got = entries(
        &p,
        &[
            Note::JoinRefused("no ask by its principal covers it"),
            Note::JoinNotYet,
            Note::JoinUnread("disk I/O error".to_owned()),
        ],
    );

    let kinds: Vec<&str> = got.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(kinds, ["rejected", "timed-out", "failed"]);
    assert_eq!(got[0].3, "no ask by its principal covers it");
    for entry in &got {
        assert_eq!(entry.1.as_deref(), Some("join_refused"));
        assert_eq!(entry.2, "room_join_request");
    }
}

#[test]
fn the_recall_writer_redacts_by_the_patterns_it_was_given_and_records_in_the_device_writer() {
    let writer = WriterId::derive(&[4; 32]);
    let (redactor, _) = Redactor::new(&["ACME-[0-9]{8}".to_owned()]).unwrap();

    let recall_writer = recall_writer(writer, Some(redactor));

    assert_eq!(recall_writer.writer, writer);
    let redact = recall_writer.redact.unwrap();
    let (text, rules, limited) = redact("token ACME-12345678 here");
    assert_eq!(text, "token [REDACTED:extra_pattern_1] here");
    assert_eq!(rules, ["extra_pattern_1"]);
    assert!(!limited);
    let chain = format!("AIza{}", "a".repeat(35)).repeat(5_000);
    let (text, _, limited) = redact(&chain);
    assert_eq!(
        (text.as_str(), limited),
        (redaction::SCAN_LIMIT_MARKER, true)
    );
    assert!(super::recall_writer(writer, None).redact.is_none());
}

#[test]
fn no_redactor_is_made_while_a_settings_layer_fails() {
    let p = Process::new();
    p.configure("recal.max_k = 10\n");
    let ctx = ctx_of(&p);
    let home = ctx.home().unwrap();
    let in_force = crate::settings::in_force(&ctx, &home, &[]);
    let mut err = Vec::new();

    let none = redactor(&ctx, &in_force, &mut err);

    assert!(none.is_none());
    let counters: Vec<Option<String>> = audited(&p).into_iter().map(|e| e.counter).collect();
    assert!(counters.contains(&Some("ingest_refused_settings_invalid".to_owned())));
}

#[test]
fn a_redactor_is_made_from_the_patterns_in_force() {
    let p = Process::new();
    p.configure("[redaction]\nextra_patterns = [\"ACME-[0-9]{8}\"]\n");
    let ctx = ctx_of(&p);
    let home = ctx.home().unwrap();
    let in_force = crate::settings::in_force(&ctx, &home, &[]);
    let mut err = Vec::new();

    let made = redactor(&ctx, &in_force, &mut err).unwrap();

    assert_eq!(made.redact_text("ACME-12345678").rules, ["extra_pattern_1"]);
    assert!(err.is_empty());
}

#[test]
fn an_mcp_server_records_each_recall_it_serves_and_logs_one_that_extends_past_the_run() {
    let mut p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript("a\nb\n")], &DEV);
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = store::Store::open(&home.store()).unwrap();
    let writer = store
        .seats()
        .unwrap()
        .into_iter()
        .find(|s| !administration::origin::is_device_seat(s))
        .unwrap()
        .writer;
    drop(store);
    let call = |id: u64, tool: &str, arguments: serde_json::Value| {
        serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": tool, "arguments": arguments}})
        .to_string()
    };
    p.lines = vec![
        call(
            1,
            "event_expand",
            serde_json::json!({"range": format!("{writer}:1-2"), "scope": "room"}),
        ),
        call(2, "stat_list", serde_json::json!({})),
    ];

    let (code, out, err) = p.invoke(&["mcp"], &DEV);

    assert_eq!((code, err.as_str()), (crate::EXIT_OK, ""));
    let replies: Vec<serde_json::Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(replies[0]["result"]["isError"], false, "{out}");
    let stats: serde_json::Value =
        serde_json::from_str(replies[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(stats["structural"]["recalls"], 1, "{stats}");
    let kinds: Vec<String> = audited(&p).into_iter().map(|e| e.kind).collect();
    assert_eq!(kinds.iter().filter(|k| *k == "recall_extended").count(), 1);
    let store = store::Store::open(&home.store()).unwrap();
    let device = administration::node::Node::find(&home, &store)
        .unwrap()
        .device_writer();
    let recalls = store
        .log(device)
        .unwrap()
        .into_iter()
        .filter(|s| s.link.header.kind == record::event::EventKind::Recall)
        .count();
    assert_eq!(recalls, 2);
    // The record the recalls and the labels grew still verifies.
    let (verified, _, err) = p.invoke(&["verify"], &DEV);
    assert_eq!((verified, err.as_str()), (crate::EXIT_OK, ""));
}
