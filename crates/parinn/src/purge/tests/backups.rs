//! The tests of what `parinn purge` says of the backups it cannot erase
//! (SEC-31).

use std::fs;

use audit::entry::{Entry, Occurrence};
use record::digest::Digest;
use serde_json::{Value, json};

use super::*;
use crate::purge::backups::left;
use crate::tests::break_audit_chain;

const PURGE: [&str; 3] = ["purge", "--writer", "A1"];

/// Backs `p`'s home up into `name`; the backup's whole path.
fn backed_up(p: &Process, name: &str) -> String {
    let dir = p.dir.path().join(name);
    let (code, _, err) = p.invoke(&["backup", "create", dir.to_str().unwrap()], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    fs::canonicalize(dir).unwrap().display().to_string()
}

#[test]
fn a_purge_lists_every_backup_it_could_not_erase() {
    let (p, _) = with_a_run();
    let (one, two) = (backed_up(&p, "one"), backed_up(&p, "two"));

    let (code, out, err) = p.invoke(&PURGE, &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(
        out.ends_with(&format!(
            "\nbackups this purge did not erase, which may still hold the purged content:\n  {one}\n  {two}\n"
        )),
        "{out}"
    );
}

#[test]
fn a_purge_gives_the_backups_in_json_and_an_empty_list_when_there_are_none() {
    let (p, _) = with_a_run();
    let one = backed_up(&p, "one");

    let (code, out, err) = p.invoke(&["purge", "--writer", "A1", "--json"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    let got: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(got["backups"], json!([one]));
    let (p, _) = with_a_run();
    let (_, out, _) = p.invoke(&["purge", "--writer", "A1", "--json"], &DEV);
    let got: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(got["backups"], json!([]));
}

#[test]
fn a_purge_says_when_the_audit_log_cannot_be_read_for_backups() {
    for more in [&[][..], &["--json"]] {
        let (p, _) = with_a_run();
        backed_up(&p, "one");
        break_audit_chain(&p);

        let (code, out, err) = p.invoke(&[&PURGE[..], more].concat(), &DEV);

        assert_eq!(code, EXIT_OK, "{err}");
        if more.is_empty() {
            assert!(
                out.contains("\nthe audit log could not be read, so the backups"),
                "{out}"
            );
        } else {
            let got: Value = serde_json::from_str(&out).unwrap();
            assert_eq!(got["backups"], Value::Null);
            assert!(got["backups_unread"].is_string(), "{out}");
        }
    }
}

fn entry(occurrence: Occurrence) -> Entry {
    Entry::next(&occurrence, 1, 0, Digest::ZERO).unwrap()
}

fn started(destination: &str) -> Entry {
    entry(Occurrence::BackupStarted { destination })
}

fn removed(destination: &str) -> Entry {
    entry(Occurrence::BackupRemoved { destination })
}

#[test]
fn a_failed_backup_that_was_removed_is_not_listed_but_any_other_there_is() {
    let failed = [started("/a"), started("/b"), removed("/b"), started("/c")];
    assert_eq!(left(&failed), ["/a", "/c"]);

    // The first backup at /a was moved away before the second failed.
    let moved = [started("/a"), started("/b"), started("/a"), removed("/a")];
    assert_eq!(left(&moved), ["/a", "/b"]);

    let again = [started("/a"), removed("/a"), started("/b"), started("/a")];
    assert_eq!(left(&again), ["/b", "/a"]);
    assert_eq!(left(&[started("/a"), started("/a")]), ["/a"]);
}

#[test]
fn a_removal_recorded_before_any_start_there_cancels_nothing() {
    assert!(left(&[removed("/a")]).is_empty());
    assert_eq!(left(&[removed("/a"), started("/a")]), ["/a"]);
    assert_eq!(left(&[started("/b"), removed("/a")]), ["/b"]);
}

#[test]
fn a_purge_the_audit_log_took_no_note_of_still_answers_for_the_backups() {
    let (p, writer) = with_a_run();
    backed_up(&p, "one");
    break_the_audit_log(&p);

    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-4")], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("the audit log took no note of it"), "{err}");
    assert!(
        err.contains("the audit log could not be read, so the backups"),
        "{err}"
    );
}

#[test]
fn a_pending_purge_lists_the_backups_when_it_is_left_and_when_it_is_finished() {
    let (p, writer) = with_a_run();
    let one = backed_up(&p, "one");
    let (home, _) = open(&p);
    let reader = rusqlite::Connection::open(home.store()).unwrap();
    reader
        .execute_batch("BEGIN; SELECT count(*) FROM events")
        .unwrap();

    let (code, _, err) = p.invoke(&["purge", "--range", &format!("{writer}:1-4")], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("pending, not finished"), "{err}");
    assert!(err.contains(&one), "{err}");
    drop(reader);
    let (code, _, err) = p.invoke(&["rebuild"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    assert!(err.contains(&one), "{err}");
    let (_, _, err) = p.invoke(&["rebuild"], &DEV);
    assert!(!err.contains(&one), "{err}");
}

#[test]
fn a_retention_purge_lists_the_backups_it_could_not_erase() {
    let mut p = Process::new();
    p.manage("[retention_policy.\"*\"]\nunparsed = 30\n");
    transcript_in(&p, "-w-a", "a.jsonl", b"one\ntwo\n");
    assert_eq!(p.invoke(&["ingest", "--all"], &DEV).0, EXIT_OK);
    let one = backed_up(&p, "one");
    let (_, _, quiet) = p.invoke(&["ingest", "--all"], &DEV);
    assert!(!quiet.contains(&one), "{quiet}");
    p.now += 31 * 86_400;
    transcript_in(&p, "-w-b", "b.jsonl", b"three\n");

    let (code, _, err) = p.invoke(&["ingest", "--all"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(err.contains(&one), "{err}");
}
