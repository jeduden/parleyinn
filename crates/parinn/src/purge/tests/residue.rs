//! The tests of a purge that fails before its erasure, and of one whose
//! erasure stands but whose last steps could not finish (SEC-31, I6).

use std::path::PathBuf;

use super::*;
use crate::tests::set_mode;

/// Puts a directory where the payload file of `writer`'s first event
/// lay, which no purge can remove; its path.
pub(crate) fn stuck(p: &Process, writer: WriterId) -> PathBuf {
    let (home, store) = open(p);
    let name = store.log(writer).unwrap()[0].payload.clone().unwrap().name;
    let path = home.store().with_file_name("payloads").join(name);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(path.join("inside")).unwrap();
    set_mode(&path.join("inside"), 0o700);
    set_mode(&path, 0o700);

    path
}

/// A process whose node ingested one line, whose content went to a
/// payload file, and whose purge will not be able to remove that file;
/// the line's writer and the file's path.
pub(super) fn with_a_stuck_payload() -> (Process, WriterId, PathBuf) {
    let p = Process::new();
    let long = format!("{}\n", "x".repeat(9_000));
    p.invoke(&["ingest", "--path", &p.transcript(&long)], &DEV);
    p.invoke(&["risk-acceptance", "record"], &DEV);
    let writer = writer_of(&p);
    let path = stuck(&p, writer);

    (p, writer, path)
}

/// A process whose purge of a payload line stands but could not clear
/// its payload file; the file's path.
pub(crate) fn with_residue() -> (Process, PathBuf) {
    let (p, writer, path) = with_a_stuck_payload();
    let (code, _, _) = p.invoke(&["purge", "--range", &format!("{writer}:1-1")], &DEV);
    assert_eq!(code, EXIT_FAILURE);

    (p, path)
}

#[test]
fn a_residue_the_purge_could_not_clear_is_audited_counted_and_said_with_its_cause() {
    for (cause, lines, why) in [
        (None, 1, "another connection held a log of the store open"),
        (Some("the disk is gone"), 2, "vacuuming the store failed"),
    ] {
        let (p, writer) = with_a_run();
        let rows = format!("('index', '{writer}:2-3'), ('vacuum', '')");
        let store = journalling(&p, &rows);
        let mut err = Vec::new();

        p.with_context(&DEV, |ctx| residue_left(ctx, &store, cause, &mut err));

        let entries = format!("the search index entries of {writer}:2-3");
        let pages = "free pages and write-ahead log frames of the store's files";
        let err = String::from_utf8(err).unwrap();
        let named = format!("pending, not finished: residue remains ({entries}, {pages})");
        assert!(err.contains(&named), "{err}");
        assert_eq!(err.lines().count(), lines, "{err}");
        assert!(err.ends_with(&cause.map_or(String::new(), |c| format!("{c}\n"))));
        let audited = counted(&p, "purge_unfinished");
        assert_eq!(audited.len(), 2, "one entry for each residue");
        for (entry, left) in audited.iter().zip([entries.as_str(), pages]) {
            assert!(entry.contains(why), "{entry}");
            assert!(
                entry.ends_with(&format!("; not cleared: {left}")),
                "{entry}"
            );
            assert!(!entry.contains("the disk is gone"), "{entry}");
        }
    }
}

/// I6: a journal that does not read still leaves the purge pending, said
/// and counted once, with no residue named.
#[test]
fn a_residue_no_one_can_name_is_said_and_counted_without_one() {
    let (p, _) = with_a_run();
    let store = journalling(&p, "('index', 'no range')");
    let mut err = Vec::new();

    p.with_context(&DEV, |ctx| residue_left(ctx, &store, None, &mut err));

    let err = String::from_utf8(err).unwrap();
    assert!(
        err.contains("not finished: residue remains; the next"),
        "{err}"
    );
    let audited = counted(&p, "purge_unfinished");
    let why = Pending::LogHeld.detail();
    assert_eq!(audited, [format!("{why}; not cleared: {UNREAD}")]);
}

/// I6: a step that failed once every residue was cleared, as over a count
/// that does not read, is counted all the same.
#[test]
fn a_step_that_failed_with_no_residue_left_is_counted_once() {
    let (p, _) = with_a_run();
    let store = journalling(&p, "('unconfirmed', 'three')");

    let left = p.with_context(&DEV, |ctx| audit_residue(ctx, &store, Pending::StepFailed));

    assert_eq!(left, []);
    let audited = counted(&p, "purge_unfinished");
    assert_eq!(audited, [Pending::StepFailed.detail()]);
}

/// I6: a purge whose vacuum alone is left, as a log is held open, is
/// pending all the same.
#[test]
fn a_command_that_still_cannot_vacuum_audits_the_free_pages_it_left() {
    let (p, _) = with_a_run();
    let mut store = journalling(&p, "('vacuum', '')");
    let reader = rusqlite::Connection::open(open(&p).0.store()).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    let count = "SELECT count(*) FROM events";
    reader.query_row(count, [], |r| r.get::<_, i64>(0)).unwrap();

    p.with_context(&DEV, |ctx| finish(ctx, &mut store, &mut Vec::new()));

    reader.execute_batch("COMMIT").unwrap();
    let left = counted(&p, "purge_unfinished");
    assert_eq!(left.len(), 2, "what it found, and why it is still there");
    assert!(left[0].contains("free pages"), "{left:?}");
    assert_eq!(left[1], Pending::CutShortThenHeld.detail());
}

#[test]
fn a_purge_that_failed_before_erasing_reports_its_cause_and_no_residue() {
    let (p, writer) = with_a_run();
    let (home, store) = open(&p);
    let refusing = "CREATE TRIGGER t BEFORE UPDATE ON events BEGIN SELECT RAISE(ABORT, 'no'); END";
    let conn = rusqlite::Connection::open(home.store()).unwrap();
    conn.execute_batch(refusing).unwrap();

    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-1")], &DEV);

    assert_eq!((code, err.lines().count()), (EXIT_FAILURE, 1), "{err}");
    assert!(store.log(writer).unwrap()[0].content.is_some());
    assert!(audited(&p).iter().all(|e| e.kind != "purge"));
    assert!(counted(&p, "purge_unfinished").is_empty());
    let failed = "a purge erased nothing: the store or the random source failed";
    assert_eq!(counted(&p, "purge_failed"), [failed]);
}

#[test]
fn a_purge_whose_erasure_stands_but_whose_residue_remains_says_so() {
    let (p, writer, _) = with_a_stuck_payload();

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
    let entry = audited(&p).into_iter().find(|e| e.kind == "purge").unwrap();
    let range = format!("purge of {writer}:1-1 (purged) by principal act ");
    assert!(entry.detail.starts_with(&range), "{}", entry.detail);
    let left = counted(&p, "purge_unfinished");
    assert_eq!(left.len(), 2, "the payload and the free pages");
    assert!(
        left[0].ends_with(&format!("the payload of {writer}:1")),
        "{left:?}"
    );
    let (_, store) = open(&p);
    assert!(
        store.log(writer).unwrap()[0].content.is_none(),
        "the erasure stands"
    );
    assert!(store.purge_pending().unwrap());
}

#[test]
fn a_purge_other_commands_overtook_too_often_says_so() {
    let overtaken = administration::AdminError::Store(store::StoreError::Overtaken);

    assert!(uncarried_because(&overtaken).contains("other commands kept recording"));
    assert!(
        uncarried_because(&administration::AdminError::NoHome)
            .contains("the store or the random source")
    );
}

/// ADM-09, I6: a purge whose search index entries are gone is pending
/// while a payload or the free pages are left, and verify says so.
#[test]
fn verify_reports_a_pending_purge_that_left_no_search_index_entries() {
    let (p, _) = with_residue();
    let writer = writer_of(&p);
    let before = counted(&p, "purge_unfinished").len();
    let payload = format!("the payload of {writer}:1");
    let pages = "free pages and write-ahead log frames of the store's files";

    let (code, out, err) = p.invoke(&["verify"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let said = format!(
        "; a purge is pending; {}; not cleared: {payload}, {pages}\n",
        pending::FINISHES
    );
    assert!(out.ends_with(&said), "the whole index is checked: {out}");
    let found = counted(&p, "purge_unfinished");
    assert_eq!(found.len(), before + 1, "once for each verify run");
    assert_eq!(found[before], Pending::CutShort.detail());
    let (_, json, _) = p.invoke(&["verify", "--json"], &DEV);
    let report: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(report["purge_residue"], serde_json::json!([payload, pages]));
    assert_eq!(report["index_residue_ranges"], serde_json::json!([]));
    assert_eq!(report["index_checked"], true);
    assert_eq!(report["index_checked_outside_pending_purges"], false);
}

/// ADM-09: every range whose search index entries verify leaves unchecked
/// is named, however many there are; of the rest it names the first few.
#[test]
fn verify_names_every_range_it_leaves_unchecked_and_the_first_of_the_payloads() {
    let (p, writer) = with_a_run();
    let ranges: Vec<String> = (1..=SHOWN + 5)
        .map(|n| format!("('index', '{writer}:{n}-{n}')"))
        .collect();
    let payloads: Vec<String> = (1..=SHOWN + 2)
        .map(|n| format!("('payload', '{n:064x} {writer}:{n}')"))
        .collect();
    let rows = format!("{}, {}", ranges.join(", "), payloads.join(", "));
    drop(journalling(&p, &rows));

    let (code, out, _) = p.invoke(&["verify"], &DEV);

    assert_eq!(code, EXIT_OK);
    let entries = out.matches("the search index entries of").count();
    assert_eq!(entries, SHOWN + 5, "{out}");
    assert_eq!(out.matches("the payload of").count(), SHOWN, "{out}");
    assert!(out.contains(" and 2 more; the search index was"), "{out}");
}

/// I6: a purge journal verify cannot read fails it, audited and counted,
/// never a purge that finished.
#[test]
fn verify_fails_on_a_purge_journal_it_cannot_read_and_counts_it() {
    let (p, _) = with_a_run();
    drop(journalling(&p, "('index', 'no range')"));

    let (code, out, err) = p.invoke(&["verify"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("journalled range of a pending purge"), "{err}");
    let why = Pending::CutShort.detail();
    let found = counted(&p, "purge_unfinished");
    assert_eq!(found, [format!("{why}; not cleared: {UNREAD}")]);
}
