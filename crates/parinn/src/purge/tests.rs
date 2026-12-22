use std::time::Duration;

use administration::home::Home;
use administration::node::Node;
use record::event::EventKind;
use record::id::{Address, Seq, WriterId};
use serde_json::Value;
use store::{Position, Store};

use super::*;
use crate::tests::{DEV, Process, audit_text, audited, set_mode, transcript_in};
use crate::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};

/// Four lines the parser leaves unread, so each is an unparsed line.
const LINES: &str = "one\ntwo\nthree\nfour\n";

fn open(p: &Process) -> (Home, Store) {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = Store::open(&home.store()).unwrap();

    (home, store)
}

/// A process whose node ingested `LINES` and accepted the open risks,
/// as a person must before a widening act; the run's writer too.
fn with_a_run() -> (Process, WriterId) {
    let p = Process::new();
    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript(LINES)], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let (code, _, err) = p.invoke(&["risk-acceptance", "record"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let writer = writer_of(&p);

    (p, writer)
}

fn writer_of(p: &Process) -> WriterId {
    let (_, store) = open(p);

    store.ingested_runs().unwrap()[0].writer
}

fn counted(p: &Process, counter: &str) -> Vec<String> {
    audited(p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some(counter))
        .map(|e| e.detail)
        .collect()
}

#[test]
fn the_command_line_wants_a_range_and_knows_only_a_reason_and_json() {
    for (args, why) in [
        (
            &["purge"][..],
            "parinn purge: want one of --range, --run, --writer, --before or --provenance\n",
        ),
        (
            &["purge", "--range"],
            "parinn purge: --range wants a value\n",
        ),
        (
            &["purge", "--range", "A1:1", "--reason"],
            "parinn purge: --reason wants a value\n",
        ),
        (
            &["purge", "--room", "r"],
            "parinn purge: unknown flag \"--room\"; want --range, --run, --writer, --before or --provenance\n",
        ),
        (
            &["purge", "--run", "r-1", "--writer", "A1"],
            "parinn purge: want one scope\n",
        ),
        (
            &["purge", "--run", "a b"],
            "parinn purge: a run name is letters, digits and - _ . / :\n",
        ),
        (
            &["purge", "--before", "yesterday"],
            "parinn purge: a time is RFC 3339, such as 2026-01-01T00:00:00Z\n",
        ),
        (
            &["purge", "--provenance", "gossip"],
            "parinn purge: not a provenance class\n",
        ),
        (&["purge", "A1:1"], "parinn purge: unexpected \"A1:1\"\n"),
    ] {
        assert_eq!(
            Process::new().invoke(args, &DEV),
            (EXIT_USAGE, String::new(), why.into()),
            "{args:?}"
        );
    }
}

#[test]
fn a_purge_without_a_terminal_is_refused_before_anything_and_counted() {
    let mut p = Process::new();
    p.terminal = false;

    let (code, out, err) = p.invoke(&["purge", "--range", "A1:1-2"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(
        err.contains("refused: a principal act needs a terminal"),
        "{err}"
    );
    assert_eq!(counted(&p, "principal_act_refused").len(), 1);
    assert!(!p.parinn_home().join("store.db").exists());
}

#[test]
fn a_widening_purge_needs_the_risk_acceptance_a_run_leaves_open() {
    let p = Process::new();
    p.invoke(&["ingest", "--path", &p.transcript(LINES)], &DEV);
    let writer = writer_of(&p);

    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:2-3")], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("residual risks are open"), "{err}");
    let (_, store) = open(&p);
    let line = store
        .event(Address::new(writer, Seq::new(2).unwrap()))
        .unwrap()
        .unwrap();
    assert!(line.content.is_some(), "nothing was erased");
    assert_eq!(counted(&p, "principal_act_refused").len(), 1);
}

#[test]
fn a_purge_erases_the_range_records_its_act_and_tombstone_and_the_record_still_verifies() {
    let (p, writer) = with_a_run();

    let (code, out, err) = p.invoke(
        &[
            "purge",
            "--range",
            &format!("{writer}:2-3"),
            "--reason",
            "a secret",
        ],
        &DEV,
    );

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(
        out.starts_with(&format!("purged 2 events of {writer}:2-3; tombstones ")),
        "{out}"
    );
    let (_, store) = open(&p);
    let log = store.log(writer).unwrap();
    let erased: Vec<bool> = log.iter().map(|s| s.content.is_none()).collect();
    assert_eq!(erased, [false, true, true, false]);
    let acts = crate::tests::recorded(&p);
    let purge = acts.iter().find(|a| a["act"] == "purge").unwrap();
    assert_eq!(purge["class"], "widening");
    assert_eq!(purge["ranges"][0], format!("{writer}:2-3"));
    assert_eq!(purge["reason"], "a secret");
    let entry = audited(&p).into_iter().find(|e| e.kind == "purge").unwrap();
    assert_eq!(entry.counter, None);
    assert!(
        entry
            .detail
            .starts_with(&format!("purge of {writer}:2-3 (purged) by principal act "))
    );
    assert!(!entry.detail.contains("secret"));
    assert_eq!(p.invoke(&["verify"], &DEV).0, EXIT_OK);
    let (_, shown, _) = p.invoke(&["event", "expand", &format!("{writer}:1-4")], &DEV);
    assert!(
        shown.contains(&format!("{writer}")) || shown.contains("one"),
        "{shown}"
    );
    assert!(!shown.contains("two") && !shown.contains("three"));
}

/// `LINES` with the bytes of each line in `purged` (1-based) zeroed.
fn zeroed(text: &str, purged: &[usize]) -> Vec<u8> {
    let mut bytes = text.as_bytes().to_vec();
    let mut at = 0;
    for (n, line) in text.split_inclusive('\n').enumerate() {
        if purged.contains(&(n + 1)) {
            bytes[at..at + line.len()].fill(0);
        }
        at += line.len();
    }

    bytes
}

fn digest(bytes: &[u8]) -> record::digest::Digest {
    record::digest::Digest::of(&[bytes])
}

/// A process whose node ingested `LINES` from the file at the returned
/// path, and accepted the open risks.
fn with_a_file() -> (Process, WriterId, std::path::PathBuf) {
    let p = Process::new();
    let path = p.transcript(LINES);
    let (code, _, err) = p.invoke(&["ingest", "--path", &path], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let (code, _, err) = p.invoke(&["risk-acceptance", "record"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let writer = writer_of(&p);

    (p, writer, path.into())
}

fn purge_of(p: &Process, range: &str) {
    let (code, _, err) = p.invoke(&["purge", "--range", range], &DEV);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
}

fn only_source(p: &Process) -> (Store, store::Source) {
    let (_, store) = open(p);
    let source = store.sources().unwrap().remove(0);

    (store, source)
}

/// SEC-31, ADM-07, REC-17: a purge recomputes its transcript source's
/// consumed-prefix hash with each purged line's bytes zeroed, so the
/// hash confirms no guess at them; only each line's position and length
/// remain, and the harness's file is untouched.
#[test]
fn a_purge_recomputes_the_prefix_hash_with_each_purged_line_zeroed() {
    let (p, writer, path) = with_a_file();

    purge_of(&p, &format!("{writer}:2-3"));

    let (store, source) = only_source(&p);
    assert_eq!(source.position.prefix, digest(&zeroed(LINES, &[2, 3])));
    assert_ne!(source.position.prefix, digest(LINES.as_bytes()));
    let places: Vec<(u64, u64)> = store
        .placed(source.id)
        .unwrap()
        .iter()
        .map(|p| (p.place.offset, p.place.length))
        .collect();
    assert_eq!(places, [(0, 4), (14, 5)]);
    let residue: Vec<(u64, u64)> = store
        .purged_places(source.id)
        .unwrap()
        .iter()
        .map(|p| (p.offset, p.length))
        .collect();
    assert_eq!(residue, [(4, 4), (8, 6)]);
    assert_eq!(
        source.purged,
        [
            store::source::Span {
                offset: 4,
                length: 4
            },
            store::source::Span {
                offset: 8,
                length: 6
            }
        ]
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), LINES);
    assert_eq!(p.invoke(&["verify"], &DEV).0, EXIT_OK);
}

#[test]
fn a_purged_source_resumes_in_its_generation_and_ingests_what_is_appended() {
    let (p, writer, path) = with_a_file();
    purge_of(&p, &format!("{writer}:2-3"));
    let more = format!("{LINES}five\nsix\n");
    std::fs::write(&path, &more).unwrap();

    let (code, _, err) = p.invoke(&["ingest", "--path", path.to_str().unwrap()], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let (store, source) = only_source(&p);
    assert_eq!(store.generations(&source.path).unwrap().len(), 1);
    assert_eq!(source.position.lines, 6);
    assert_eq!(source.position.prefix, digest(&zeroed(&more, &[2, 3])));
    assert_eq!(p.invoke(&["verify"], &DEV).0, EXIT_OK);

    purge_of(&p, &format!("{writer}:6-6"));
    purge_of(&p, &format!("{writer}:1-1"));

    let (_, source) = only_source(&p);
    assert_eq!(
        source.position.prefix,
        digest(&zeroed(&more, &[1, 2, 3, 6]))
    );
    assert_eq!(source.purged.len(), 4);
    assert_eq!(p.invoke(&["verify"], &DEV).0, EXIT_OK);
}

#[test]
fn a_purge_of_the_last_lines_zeroes_them_to_the_end_of_the_prefix() {
    let (p, writer, _) = with_a_file();

    purge_of(&p, &format!("{writer}:4-4"));

    let (_, source) = only_source(&p);
    assert_eq!(source.position.prefix, digest(&zeroed(LINES, &[4])));
    assert_eq!(p.invoke(&["verify"], &DEV).0, EXIT_OK);
}

#[test]
fn a_purge_whose_transcript_is_gone_leaves_a_hash_that_confirms_nothing() {
    let (p, writer, path) = with_a_file();
    std::fs::remove_file(path).unwrap();

    purge_of(&p, &format!("{writer}:2-3"));

    let (_, source) = only_source(&p);
    assert_eq!(source.position.prefix, store::source::unconfirmable());
    assert_ne!(source.position.prefix, digest(LINES.as_bytes()));
    assert_eq!(counted(&p, "transcript_prefix_unconfirmed").len(), 1);
    assert_eq!(open(&p).1.unconfirmed().unwrap(), 0, "audited, so cleared");
    assert_eq!(p.invoke(&["verify"], &DEV).0, EXIT_OK);
}

/// Puts a file where `p`'s audit log is, so it takes no entry; the log
/// itself is kept beside it.
fn break_the_audit_log(p: &Process) {
    let (audit, kept) = (p.parinn_home().join("audit"), p.parinn_home().join("kept"));
    std::fs::rename(&audit, kept).unwrap();
    std::fs::write(&audit, "").unwrap();
    set_mode(&audit, 0o600);
}

/// Puts `p`'s audit log back.
fn mend_the_audit_log(p: &Process) {
    let (audit, kept) = (p.parinn_home().join("audit"), p.parinn_home().join("kept"));
    std::fs::remove_file(&audit).unwrap();
    std::fs::rename(kept, audit).unwrap();
}

/// SEC-31, I6: the purge command stops when the audit log takes no note
/// of the purge, before it audits the source it could not confirm. The
/// count stays journalled, and the next command audits it.
#[test]
fn a_purge_the_audit_log_took_no_note_of_leaves_its_unconfirmed_source_for_the_next_command() {
    let (p, writer, path) = with_a_file();
    std::fs::remove_file(path).unwrap();
    break_the_audit_log(&p);

    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:2-3")], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("the audit log took no note of it"), "{err}");
    let (_, source) = only_source(&p);
    assert_eq!(source.position.prefix, store::source::unconfirmable());
    assert_eq!(open(&p).1.unconfirmed().unwrap(), 1, "its audit is owed");
    mend_the_audit_log(&p);
    assert!(counted(&p, "transcript_prefix_unconfirmed").is_empty());

    assert_eq!(p.invoke(&["rebuild"], &DEV).0, EXIT_OK);

    assert_eq!(counted(&p, "transcript_prefix_unconfirmed").len(), 1);
    assert_eq!(open(&p).1.unconfirmed().unwrap(), 0);
}

#[test]
fn a_purge_whose_transcript_was_rewritten_leaves_a_hash_that_confirms_nothing() {
    let (p, writer, path) = with_a_file();
    std::fs::write(path, "uno\ndos\ntres\ncuatro\n").unwrap();

    purge_of(&p, &format!("{writer}:2-3"));

    let (_, source) = only_source(&p);
    assert_eq!(source.position.prefix, store::source::unconfirmable());
}

#[test]
fn a_range_written_by_label_is_purged_and_json_names_what_it_did() {
    let (p, writer) = with_a_run();

    let (code, out, err) = p.invoke(&["purge", "--range", "A1·4–4", "--json"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let got: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(got["purged"], 1);
    assert_eq!(got["ranges"], serde_json::json!([format!("{writer}:4-4")]));
    assert!(got["act"].as_str().unwrap().contains(':'));
    assert!(got["tombstones"][0].as_str().unwrap().contains(':'));
    assert_eq!((&got["kept"], &got["undated"]), (&0.into(), &0.into()));
}

#[test]
fn a_range_that_names_no_writer_or_a_foreign_room_is_refused_saying_why() {
    let (p, writer) = with_a_run();
    let other_room = record::id::RoomId::derive(&[3; 32], &[3; 16]);

    for (range, why) in [
        ("A99:1-2".to_owned(), "no writer has that label"),
        ("nonsense".to_owned(), "not an address or range"),
        (
            format!("parinn:room/{other_room}/w/{writer}/1-2"),
            "the writer has no seat in the room the address names",
        ),
    ] {
        let (code, _, err) = p.invoke(&["purge", "--range", &range], &DEV);

        assert_eq!(code, EXIT_FAILURE, "{range}");
        assert!(err.contains(why), "{range}: {err}");
    }
}

#[test]
fn a_range_holding_an_event_a_purge_keeps_is_refused_audited_and_counted_once_a_kind() {
    let (p, _) = with_a_run();
    let (home, store) = open(&p);
    let device = Node::find(&home, &store).unwrap().device_writer();
    drop(store);

    let (code, out, err) = p.invoke(&["purge", "--range", &format!("{device}:1-3")], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.starts_with("parinn purge: refused:\n  "), "{err}");
    assert!(err.contains("event, which a purge keeps"), "{err}");
    let kinds: Vec<String> = counted(&p, "purge_refused");
    assert!(
        kinds.len() >= 2 && kinds.iter().all(|d| d.contains("a kind a purge keeps")),
        "{kinds:?}"
    );
    let keys: Vec<String> = audited(&p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("purge_refused"))
        .map(|e| e.detail)
        .collect();
    let distinct: std::collections::BTreeSet<_> = keys.iter().collect();
    assert_eq!(distinct.len(), keys.len(), "one entry for each kind");
    assert!(keys.iter().any(|d| d.ends_with("key_event")), "{keys:?}");
}

#[test]
fn a_range_with_nothing_left_to_erase_is_refused() {
    let (p, writer) = with_a_run();
    let range = format!("{writer}:1-1");
    assert_eq!(p.invoke(&["purge", "--range", &range], &DEV).0, EXIT_OK);

    let (code, _, err) = p.invoke(&["purge", "--range", &range], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("the writer holds no event in the range"),
        "{err}"
    );
    assert!(counted(&p, "purge_refused")[0].contains("holds no event"));
}

#[test]
fn a_run_with_a_pending_ingest_marker_is_refused_naming_its_writer() {
    let (p, writer) = with_a_run();
    let (_, mut store) = open(&p);
    let source = store.sources().unwrap().remove(0);
    let behind = Position {
        seen: source.position.offset + 100,
        ..source.position
    };
    store.advance(source.id, &behind).unwrap();
    drop(store);

    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-2")], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains(&format!("writer {writer} has a pending ingest marker")),
        "{err}"
    );
    assert!(counted(&p, "purge_refused")[0].contains("pending ingest marker"));
}

#[test]
fn the_causes_of_a_refusal_are_named_up_to_a_limit_and_the_rest_counted() {
    let kept = |n: u64| Refusal::Kept {
        address: Address::new(WriterId::derive(&[1; 32]), Seq::new(n).unwrap()),
        kind: EventKind::KeyEvent,
    };
    let all: Vec<Refusal> = (1..=5).map(kept).collect();

    let text = describe(&all, 3);

    assert_eq!(text.lines().count(), 4);
    assert!(text.ends_with("  and 2 more"), "{text}");
    assert_eq!(describe(&all[..1], 3).lines().count(), 1);
}

#[test]
fn a_residue_the_purge_could_not_clear_is_audited_counted_and_said() {
    let p = Process::new();
    let mut err = Vec::new();

    let code = p.with_context(&DEV, |ctx| residue(ctx, &mut err));

    assert_eq!(code, EXIT_FAILURE);
    assert!(
        String::from_utf8(err)
            .unwrap()
            .contains("pending, not finished: residue remains")
    );
    assert_eq!(counted(&p, "purge_unfinished").len(), 1);
}

#[test]
fn the_command_that_finishes_a_purge_audits_the_sources_it_could_not_confirm() {
    let (p, _) = with_a_run();
    // What a purge whose finishing step failed leaves journalled.
    let mut store = journalling(&p, "('vacuum', ''), ('unconfirmed', '2')");

    p.with_context(&DEV, |ctx| finish(ctx, &mut store));

    assert_eq!(counted(&p, "transcript_prefix_unconfirmed").len(), 2);
    assert!(counted(&p, "purge_unfinished").is_empty(), "it finished");
    assert!(!store.purge_pending().unwrap(), "audited, so cleared");
    p.with_context(&DEV, |ctx| finish(ctx, &mut store));
    let again = counted(&p, "transcript_prefix_unconfirmed").len();
    assert_eq!(again, 2, "audited once");
}

/// A store whose purge journal holds `rows`, each a kind and a target.
pub(crate) fn journalling(p: &Process, rows: &str) -> Store {
    let (home, store) = open(p);
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS purge_journal (
                 id INTEGER PRIMARY KEY, kind TEXT NOT NULL, target TEXT NOT NULL,
                 UNIQUE (kind, target)
             ) STRICT;
             INSERT INTO purge_journal (kind, target) VALUES {rows};"
        ))
        .unwrap();

    store
}

#[test]
fn each_source_a_purge_could_not_read_is_audited_counted_and_then_cleared() {
    let (p, _) = with_a_run();
    let mut store = journalling(&p, "('unconfirmed', '2')");

    p.with_context(&DEV, |ctx| audit_unconfirmed(ctx, &mut store));

    assert_eq!(counted(&p, "transcript_prefix_unconfirmed").len(), 2);
    assert_eq!(store.unconfirmed().unwrap(), 0);
}

#[test]
fn a_source_the_audit_log_takes_no_entry_for_stays_journalled_until_it_does() {
    let (p, _) = with_a_run();
    let mut store = journalling(&p, "('unconfirmed', '2')");
    break_the_audit_log(&p);

    p.with_context(&DEV, |ctx| audit_unconfirmed(ctx, &mut store));

    assert_eq!(
        store.unconfirmed().unwrap(),
        2,
        "none audited, none cleared"
    );
    mend_the_audit_log(&p);
    assert!(counted(&p, "transcript_prefix_unconfirmed").is_empty());
    p.with_context(&DEV, |ctx| finish(ctx, &mut store));
    assert_eq!(counted(&p, "transcript_prefix_unconfirmed").len(), 2);
    assert_eq!(store.unconfirmed().unwrap(), 0);
    assert!(
        counted(&p, "purge_unfinished").is_empty(),
        "no step was left"
    );
}

#[test]
fn only_the_sources_the_audit_log_took_an_entry_for_leave_the_journal() {
    let (p, _) = with_a_run();
    let mut store = journalling(&p, "('unconfirmed', '3')");
    let mut takes = [true, false, true].into_iter();

    clear_as_noted(&mut store, &mut || takes.next().unwrap_or(false)).unwrap();

    assert_eq!(
        store.unconfirmed().unwrap(),
        2,
        "one audited, two still owed"
    );
    assert_eq!(takes.next(), Some(true), "the pass stopped at the refusal");
}

#[test]
fn a_count_of_unconfirmed_sources_that_does_not_read_is_logged_and_audits_none() {
    let (p, _) = with_a_run();
    let mut store = journalling(&p, "('unconfirmed', 'three')");

    p.with_context(&DEV, |ctx| finish(ctx, &mut store));

    assert!(counted(&p, "transcript_prefix_unconfirmed").is_empty());
    assert_eq!(
        counted(&p, "purge_unfinished").len(),
        1,
        "the damaged journal is audited as residue"
    );
    assert!(
        store.unconfirmed().is_err(),
        "and the count is left as it is"
    );
}

#[test]
fn a_purge_that_failed_before_erasing_reports_its_cause_and_no_residue() {
    let (p, _) = with_a_run();
    let mut err = Vec::new();

    let code = p.with_context(&DEV, |ctx| {
        unfinished(ctx, false, "the store is gone", &mut err)
    });

    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(
        String::from_utf8(err).unwrap(),
        "parinn purge: the store is gone\n"
    );
    assert!(counted(&p, "purge_unfinished").is_empty());
}

#[test]
fn a_purge_whose_erasure_stands_but_whose_residue_remains_says_so() {
    let p = Process::new();
    let long = format!("{}\n", "x".repeat(9_000));
    p.invoke(&["ingest", "--path", &p.transcript(&long)], &DEV);
    p.invoke(&["risk-acceptance", "record"], &DEV);
    let writer = writer_of(&p);
    let (home, store) = open(&p);
    let name = store.log(writer).unwrap()[0].payload.clone().unwrap().name;
    drop(store);
    // A payload file that cannot be removed: a directory in its place.
    let path = home.store().parent().unwrap().join("payloads").join(&name);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(path.join("inside")).unwrap();
    crate::tests::set_mode(&path.join("inside"), 0o700);
    crate::tests::set_mode(&path, 0o700);

    let (code, out, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-1")], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(
        err.contains("pending, not finished: residue remains"),
        "{err}"
    );
    assert!(
        err.trim_end().lines().count() >= 2,
        "the cause follows: {err}"
    );
    assert_eq!(counted(&p, "purge_unfinished").len(), 1);
    let (_, store) = open(&p);
    assert!(
        store.log(writer).unwrap()[0].content.is_none(),
        "the erasure stands"
    );
    assert!(store.purge_pending().unwrap());
}

#[test]
fn a_purge_the_vacuum_could_not_follow_is_counted_and_fails_though_the_erasure_stands() {
    let (p, writer) = with_a_run();
    let (home, _) = open(&p);
    let reader = rusqlite::Connection::open(home.store()).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    reader
        .query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0))
        .unwrap();
    let held = Duration::from_secs(5);
    assert!(held.as_secs() > 0);

    let (code, out, err) = p.invoke(&["purge", "--range", &format!("{writer}:2-2")], &DEV);

    reader.execute_batch("COMMIT").unwrap();
    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(
        err.contains("pending, not finished: residue remains"),
        "{err}"
    );
    assert!(!err.contains("erased"), "{err}");
    assert_eq!(counted(&p, "purge_unfinished").len(), 1);
    assert!(
        audited(&p).iter().any(|e| e.kind == "purge"),
        "the purge itself was audited"
    );
}

/// A process whose purge of a payload line stands but could not clear
/// its payload file; the file's path.
fn with_residue() -> (Process, std::path::PathBuf) {
    let p = Process::new();
    let long = format!("{}\n", "x".repeat(9_000));
    p.invoke(&["ingest", "--path", &p.transcript(&long)], &DEV);
    p.invoke(&["risk-acceptance", "record"], &DEV);
    let writer = writer_of(&p);
    let (home, store) = open(&p);
    let name = store.log(writer).unwrap()[0].payload.clone().unwrap().name;
    drop(store);
    let path = home.store().parent().unwrap().join("payloads").join(&name);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(path.join("inside")).unwrap();
    crate::tests::set_mode(&path.join("inside"), 0o700);
    crate::tests::set_mode(&path, 0o700);
    assert_eq!(
        p.invoke(&["purge", "--range", &format!("{writer}:1-1")], &DEV)
            .0,
        EXIT_FAILURE
    );

    (p, path)
}

#[test]
fn the_next_rebuild_or_ingest_finishes_what_a_purge_left_and_a_stuck_step_is_counted_again() {
    let (p, path) = with_residue();
    let before = counted(&p, "purge_unfinished").len();

    let (code, _, err) = p.invoke(&["rebuild"], &DEV);

    assert_eq!(
        (code, err.as_str()),
        (EXIT_OK, ""),
        "a stuck step stops no command"
    );
    assert_eq!(counted(&p, "purge_unfinished").len(), before + 1);
    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript("more\n")], &DEV);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(counted(&p, "purge_unfinished").len(), before + 2);

    std::fs::remove_dir_all(&path).unwrap();
    let (code, _, _) = p.invoke(&["rebuild"], &DEV);

    assert_eq!(code, EXIT_OK);
    assert_eq!(
        counted(&p, "purge_unfinished").len(),
        before + 2,
        "finished, nothing more counted"
    );
    let (_, store) = open(&p);
    assert!(!store.purge_pending().unwrap());
}

/// Puts a purged event's posting back in the search index and its step
/// back in the purge journal: what a kill after the purge's transaction
/// and before its finishing steps leaves (ENG-06).
fn cut_short_after_its_transaction(p: &Process, writer: WriterId, seq: u64, text: &str) {
    let (home, store) = open(p);
    assert!(!store.purge_pending().unwrap());
    drop(store);
    let address = Address {
        writer,
        seq: Seq::new(seq).unwrap(),
    };
    let row = store::search_index::row_id_of(address).unwrap();
    let index = rusqlite::Connection::open(home.root().join("search_index")).unwrap();
    index
        .execute(
            "INSERT INTO events_fts (rowid, text) VALUES (?1, ?2)",
            rusqlite::params![row, text],
        )
        .unwrap();
    let record = rusqlite::Connection::open(home.store()).unwrap();
    record
        .execute(
            "INSERT INTO purge_journal (kind, target) VALUES ('index', ?1), ('vacuum', '')",
            [format!("{writer}:{seq}-{seq}")],
        )
        .unwrap();
}

#[test]
fn verify_reports_a_purge_a_kill_left_unfinished_exits_0_and_changes_nothing() {
    let (p, writer) = with_a_run();
    let range = format!("{writer}:2-2");
    assert_eq!(p.invoke(&["purge", "--range", &range], &DEV).0, EXIT_OK);
    cut_short_after_its_transaction(&p, writer, 2, "two");
    let (home, _) = open(&p);
    let before = std::fs::read(home.root().join("search_index")).unwrap();
    let counted_before = counted(&p, "purge_unfinished").len();

    let (code, out, err) = p.invoke(&["verify"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(
        out.contains(&format!(
            "; a purge was cut short before it finished, so its residue stays until the next \
             purge, ingest or rebuild clears it, and the search index was checked outside the \
             address ranges of pending purges: {range}"
        )),
        "{out}"
    );
    let (_, store) = open(&p);
    assert!(store.purge_pending().unwrap(), "verify finishes nothing");
    drop(store);
    assert_eq!(
        std::fs::read(home.root().join("search_index")).unwrap(),
        before,
        "verify leaves the index as it found it"
    );
    assert_eq!(counted(&p, "purge_unfinished").len(), counted_before + 1);
    let (_, json, _) = p.invoke(&["verify", "--json"], &DEV);
    let report: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(report["pending_purges"], serde_json::json!([range]));
    assert_eq!(report["index_checked"], true);
    assert_eq!(report["index_checked_outside_pending_purges"], true);
}

/// Puts `text` in the search index as the entry of `writer`'s event
/// `seq`, in place of the one the record derives.
fn forge_entry(p: &Process, writer: WriterId, seq: u64, text: &str) {
    let address = Address {
        writer,
        seq: Seq::new(seq).unwrap(),
    };
    let row = store::search_index::row_id_of(address).unwrap();
    let (home, _) = open(p);
    let index = rusqlite::Connection::open(home.root().join("search_index")).unwrap();
    index
        .execute("DELETE FROM events_fts WHERE rowid = ?1", [row])
        .unwrap();
    index
        .execute(
            "INSERT INTO events_fts (rowid, text) VALUES (?1, ?2)",
            rusqlite::params![row, text],
        )
        .unwrap();
}

#[test]
fn a_forged_entry_outside_a_pending_purges_ranges_fails_verify() {
    let (p, writer) = with_a_run();
    let range = format!("{writer}:2-2");
    assert_eq!(p.invoke(&["purge", "--range", &range], &DEV).0, EXIT_OK);
    cut_short_after_its_transaction(&p, writer, 2, "two");
    forge_entry(&p, writer, 4, "forged");

    let (code, _, err) = p.invoke(&["verify"], &DEV);

    assert_eq!(code, crate::EXIT_INTEGRITY);
    assert!(err.contains("derived artifact consistency"), "{err}");
    let (code, json, _) = p.invoke(&["verify", "--json"], &DEV);
    assert_eq!(code, crate::EXIT_INTEGRITY);
    assert!(json.contains("derived_artifact_consistency"), "{json}");
}

#[test]
fn a_forged_entry_inside_a_pending_purges_ranges_is_left_unchecked() {
    let (p, writer) = with_a_run();
    let range = format!("{writer}:2-2");
    assert_eq!(p.invoke(&["purge", "--range", &range], &DEV).0, EXIT_OK);
    cut_short_after_its_transaction(&p, writer, 2, "two");
    forge_entry(&p, writer, 2, "forged");

    let (code, json, err) = p.invoke(&["verify", "--json"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let report: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(report["pending_purges"], serde_json::json!([range]));
    assert_eq!(report["index_checked"], true);
}

#[test]
fn a_pending_purge_and_an_index_not_derived_in_time_leave_the_whole_index_unchecked() {
    let (mut p, writer) = with_a_run();
    let range = format!("{writer}:2-2");
    assert_eq!(p.invoke(&["purge", "--range", &range], &DEV).0, EXIT_OK);
    cut_short_after_its_transaction(&p, writer, 2, "two");
    forge_entry(&p, writer, 4, "forged");
    let before = counted(&p, "verify_timed_out").len();
    p.clock_step = 100;

    let (code, out, err) = p.invoke(&["verify"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(
        out.contains(&format!(
            "; a purge was cut short before it finished, so its residue stays until the next \
             purge, ingest or rebuild clears it, in the address ranges of pending purges: \
             {range}; the search index was not derived \
             again in time, so it is unchecked: run parinn verify again"
        )),
        "{out}"
    );
    let (_, json, _) = p.invoke(&["verify", "--json"], &DEV);
    let report: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(report["pending_purges"], serde_json::json!([range]));
    assert_eq!(report["index_checked"], false);
    assert_eq!(report["index_checked_outside_pending_purges"], false);
    assert_eq!(counted(&p, "verify_timed_out").len(), before + 2);
}

#[test]
fn once_the_next_rebuild_finishes_the_purge_verify_finds_nothing_unfinished() {
    let (p, writer) = with_a_run();
    let range = format!("{writer}:2-2");
    assert_eq!(p.invoke(&["purge", "--range", &range], &DEV).0, EXIT_OK);
    cut_short_after_its_transaction(&p, writer, 2, "two");
    assert_eq!(p.invoke(&["rebuild"], &DEV).0, EXIT_OK);

    let (code, json, err) = p.invoke(&["verify", "--json"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let report: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(report["pending_purges"], serde_json::json!([]));
    assert_eq!(report["index_checked"], true);
    assert_eq!(report["index_checked_outside_pending_purges"], false);
    let (home, _) = open(&p);
    let index = std::fs::read(home.root().join("search_index")).unwrap();
    assert!(
        !index.windows(3).any(|w| w == b"two"),
        "no posting of the purged text stays"
    );
}

#[test]
fn finishing_left_residue_when_a_step_failed_or_the_logs_were_held_open() {
    let done = |nothing, vacuumed| {
        Ok(store::Finished {
            nothing,
            vacuumed,
            ..store::Finished::default()
        })
    };

    assert!(!left_over(&done(true, false)), "nothing to finish");
    assert!(!left_over(&done(false, true)), "finished");
    assert!(left_over(&done(false, false)), "the logs were held open");
    assert!(left_over(&Err(store::StoreError::NoIndex)));
}

#[test]
fn failures_say_what_failed_and_a_failure_to_audit_is_only_logged() {
    let Failure::Plain(why) = unnoted("the disk is full") else {
        panic!("a plain failure");
    };
    assert_eq!(
        why,
        "the purge is recorded, but the audit log took no note of it: the disk is full"
    );
    crate::logged("a step", Ok::<(), String>(()));
    crate::logged("a step", Err::<(), _>("it failed"));
}

#[test]
fn a_home_of_a_newer_store_is_refused_by_the_purge_before_anything_else() {
    let (p, writer) = with_a_run();
    let (home, store) = open(&p);
    drop(store);
    let conn = rusqlite::Connection::open(home.store()).unwrap();
    conn.execute(
        "UPDATE meta SET value = '9' WHERE key = 'schema_version'",
        [],
    )
    .unwrap();
    drop(conn);

    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-1")], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("newer than this parinn's"), "{err}");
}

#[test]
fn a_full_address_of_the_writer_s_own_room_is_purged_and_each_kind_kept_is_audited_once() {
    let (p, writer) = with_a_run();
    let (_, store) = open(&p);
    let room = store.seat(writer).unwrap().unwrap().room;
    drop(store);

    let full = format!("parinn:room/{room}/w/{writer}/1-1");
    let (code, out, err) = p.invoke(&["purge", "--range", &full], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{out}");
    let kept = |n| Refusal::Kept {
        address: Address::new(writer, Seq::new(n).unwrap()),
        kind: EventKind::KeyEvent,
    };
    p.with_context(&DEV, |ctx| {
        audit_refusals(ctx, &[kept(1), kept(2), kept(3)])
    });
    assert_eq!(counted(&p, "purge_refused").len(), 1);
}

#[test]
fn ingest_refuses_a_repeated_line_naming_a_purged_event_and_audits_each_refusal() {
    let p = Process::new();
    let line = |n: u32| format!("{{\"type\":\"x\",\"uuid\":\"u{n}\",\"t\":\"secret {n}\"}}\n");
    let parent: String = (1..=3).map(line).collect();
    transcript_in(&p, "-w-a", "parent.jsonl", parent.as_bytes());
    assert_eq!(p.invoke(&["ingest", "--all"], &DEV).0, EXIT_OK);
    assert_eq!(p.invoke(&["risk-acceptance", "record"], &DEV).0, EXIT_OK);
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let writer = Store::open(&home.store()).unwrap().ingested_runs().unwrap()[0].writer;
    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-3")], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let late = format!("{}{}", parent, line(9));
    transcript_in(&p, "-w-a", "late-fork.jsonl", late.as_bytes());

    let (code, _, err) = p.invoke(&["ingest", "--all"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let audit = audit_text(&p);
    assert_eq!(
        audit
            .matches("refused a repeated line whose `uuid` names a purged event, in late-fork")
            .count(),
        3,
        "{audit}"
    );
    let (_, out, _) = p.invoke(&["status", "--json"], &DEV);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["counters"]["repeat_of_purged_refused"]["total"], 3);
    assert!(!audit.contains("secret"), "{audit}");
}

/// Whether each event of `writer` still holds content.
fn held(p: &Process, writer: WriterId) -> Vec<bool> {
    let (_, store) = open(p);
    let log = store.log(writer).unwrap();

    log.iter().map(|e| e.content.is_some()).collect()
}

#[test]
fn a_run_scope_purges_the_whole_run_and_names_the_scope_it_selected() {
    let (p, writer) = with_a_run();
    let (_, store) = open(&p);
    let run = store.ingested_runs().unwrap()[0].run_name();
    drop(store);

    let (code, out, err) = p.invoke(&["purge", "--run", &run], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{out}");
    assert!(
        out.starts_with(&format!("purged 4 events of {writer}:1-4; tombstones ")),
        "{out}"
    );
    assert_eq!(held(&p, writer), [false; 4]);
    let acts = crate::tests::recorded(&p);
    let act = acts.iter().find(|a| a["act"] == "purge").unwrap();
    assert_eq!(act["scope"], format!("run {run}"));
    let entry = audited(&p).into_iter().find(|e| e.kind == "purge").unwrap();
    assert!(
        entry.detail.ends_with(&format!(", selected by run {run}")),
        "{}",
        entry.detail
    );
    assert_eq!(p.invoke(&["verify"], &DEV).0, EXIT_OK);
}

#[test]
fn a_writer_scope_takes_a_label_and_a_second_run_of_it_finds_nothing_left() {
    let (p, writer) = with_a_run();

    let (code, out, err) = p.invoke(&["purge", "--writer", "A1", "--json"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{out}");
    let got: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(got["purged"], 4);
    assert_eq!(got["ranges"], serde_json::json!([format!("{writer}:1-4")]));
    let (code, _, err) = p.invoke(&["purge", "--writer", &writer.to_string()], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("the scope holds no event left to purge"),
        "{err}"
    );
    assert_eq!(counted(&p, "purge_refused").len(), 1);
}

#[test]
fn a_time_window_purges_what_is_dated_before_it_and_says_what_it_could_not_date() {
    let p = Process::new();
    let lines = concat!(
        r#"{"type":"queue-operation","operation":"dequeue","timestamp":"2025-12-31T23:59:59Z"}"#,
        "\n",
        r#"{"type":"queue-operation","operation":"dequeue","timestamp":"2026-01-01T00:00:00Z"}"#,
        "\n",
        "undated\n",
    );
    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript(lines)], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    p.invoke(&["risk-acceptance", "record"], &DEV);
    let writer = writer_of(&p);

    let (code, out, err) = p.invoke(&["purge", "--before", "2026-01-01"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{out}");
    assert!(
        out.contains("kept 1 events with no transcript timestamp"),
        "{out}"
    );
    assert_eq!(held(&p, writer), [false, true, true]);
}

#[test]
fn a_scope_over_a_run_with_a_pending_ingest_marker_is_refused() {
    let (p, writer) = with_a_run();
    let (_, mut store) = open(&p);
    let source = store.sources().unwrap().remove(0);
    let behind = Position {
        seen: source.position.offset + 100,
        ..source.position
    };
    store.advance(source.id, &behind).unwrap();
    drop(store);

    for scope in [
        ["--writer".to_owned(), writer.to_string()],
        ["--provenance".to_owned(), "web".to_owned()],
    ] {
        let (code, _, err) = p.invoke(&["purge", &scope[0], &scope[1]], &DEV);
        assert_eq!(code, EXIT_FAILURE);
        assert!(err.contains("pending ingest marker"), "{err}");
    }
    assert_eq!(held(&p, writer), [true; 4]);
}
