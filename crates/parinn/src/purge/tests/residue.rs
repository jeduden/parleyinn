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
pub(super) fn with_residue() -> (Process, PathBuf) {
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
        let p = Process::new();
        let mut err = Vec::new();

        let code = p.with_context(&DEV, |ctx| residue(ctx, cause, &mut err));

        assert_eq!(code, EXIT_FAILURE);
        let err = String::from_utf8(err).unwrap();
        assert!(err.contains("pending, not finished: residue remains"));
        assert_eq!(err.lines().count(), lines, "{err}");
        assert!(err.ends_with(&cause.map_or(String::new(), |c| format!("{c}\n"))));
        let audited = counted(&p, "purge_unfinished");
        assert_eq!(audited.len(), 1);
        assert!(audited[0].contains(why), "{audited:?}");
        assert!(!audited[0].contains("the disk is gone"), "{audited:?}");
    }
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
    assert_eq!(counted(&p, "purge_unfinished").len(), 1);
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
