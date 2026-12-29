use std::fs;

use record::digest::Digest;
use record::id::{Address, Seq, WriterId};
use testkit::TempDir;

use super::*;
use crate::entry::{Counter, Erased, Kind, Occurrence};

mod unfinished;

const FAILED: Occurrence = Occurrence::Degraded {
    kind: Kind::Failed,
    counter: Counter::HookPanicked,
    operation: "hook SessionStart",
    detail: "panic recovered",
};

const IGNORED: Occurrence = Occurrence::Keyed {
    kind: Kind::Rejected,
    counter: Counter::TrustPolicyKeyIgnored,
    operation: "ingest",
    detail: "ignored trust policy key for",
    key: "web",
};

fn log(dir: &TempDir) -> Log {
    Log::new(dir.path().join("audit"))
}

#[cfg(unix)]
fn mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn files_are_named_by_their_six_digit_number() {
    let log = Log::new(PathBuf::from("/h/audit"));
    assert_eq!(log.dir(), Path::new("/h/audit"));
    assert_eq!(log.file(1), PathBuf::from("/h/audit/audit-000001.jsonl"));
    assert_eq!(log.file(42), PathBuf::from("/h/audit/audit-000042.jsonl"));
    assert_eq!(file_number("audit-000042.jsonl"), Some(42));
    for name in [
        "audit-42.jsonl",
        "audit-00004x.jsonl",
        "lock",
        "audit-000000.jsonl",
    ] {
        assert_eq!(file_number(name), None, "{name}");
    }
}

#[test]
fn the_first_append_makes_the_log_owner_only_and_chains_from_zero() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    let first = log.append(&FAILED, 100).unwrap();
    assert_eq!(first.number, 1);
    assert_eq!(first.prev_hash, Digest::ZERO);
    let second = log.append(&IGNORED, 101).unwrap();
    assert_eq!(second.number, 2);
    assert_eq!(second.prev_hash, first.hash);
    let text = fs::read_to_string(log.file(1)).unwrap();
    assert_eq!(
        text,
        format!("{}\n{}\n", first.line().unwrap(), second.line().unwrap())
    );
    #[cfg(unix)]
    {
        assert_eq!(mode(log.dir()), 0o700);
        assert_eq!(mode(&log.file(1)), 0o600);
        assert_eq!(mode(&log.dir().join("lock")), 0o600);
    }
    assert_eq!(log.entries().unwrap(), vec![first, second]);
}

/// NFR-04: what an ingest found of many lines goes to the log in one
/// chain, an entry each, whether or not one lock holds them all.
#[test]
fn many_occurrences_are_appended_in_order_an_entry_each() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append_all(&[], 0).unwrap();
    assert!(!log.dir().exists(), "none makes no log");
    let first = log.append(&FAILED, 1).unwrap();
    let mut many = vec![IGNORED; AT_ONCE];
    many.push(FAILED);

    log.append_all(&many, 2).unwrap();

    assert_eq!(log.verify().unwrap().entries, 2 + AT_ONCE as u64);
    let entries = log.entries().unwrap();
    assert_eq!(entries[1].prev_hash, first.hash);
    assert_eq!(entries[1].detail, entries[AT_ONCE].detail);
    assert_eq!(entries[AT_ONCE + 1].detail, first.detail);
}

/// I6: entries that could not be appended are a failure, never lost
/// unseen.
#[test]
fn many_occurrences_fail_as_one_does() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    fs::write(log.dir(), "").unwrap();
    assert!(matches!(
        log.append_all(&[FAILED], 0),
        Err(AuditError::Io { .. })
    ));
    fs::remove_file(log.dir()).unwrap();
    fs::create_dir_all(log.file(1)).unwrap();
    assert!(matches!(
        log.append_all(&[FAILED], 0),
        Err(AuditError::Io { .. })
    ));
}

#[test]
fn a_file_that_reached_the_rotation_size_continues_the_chain_in_the_next() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    let last = log.append(&FAILED, 1).unwrap();
    let padding = usize::try_from(ROTATE_AT).unwrap();
    // Grow the first file to the rotation size with whole entries.
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(log.file(1))
        .unwrap();
    let mut prev = last;
    let mut written = fs::metadata(log.file(1)).unwrap().len();
    while written < ROTATE_AT {
        let e = Entry::next(&FAILED, prev.number + 1, 2, prev.hash).unwrap();
        let line = format!("{}\n", e.line().unwrap());
        file.write_all(line.as_bytes()).unwrap();
        written += line.len() as u64;
        prev = e;
    }
    assert!(usize::try_from(written).unwrap() >= padding);
    let next = log.append(&IGNORED, 3).unwrap();
    assert_eq!(next.number, prev.number + 1);
    assert_eq!(next.prev_hash, prev.hash);
    assert_eq!(
        fs::read_to_string(log.file(2)).unwrap(),
        format!("{}\n", next.line().unwrap())
    );
    #[cfg(unix)]
    assert_eq!(mode(&log.file(2)), 0o600);
    let checked = log.verify().unwrap();
    assert_eq!(checked.files, 2);
    assert_eq!(checked.entries, next.number);
}

#[test]
fn an_empty_last_file_takes_the_next_entry_chained_to_the_file_before() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    let first = log.append(&FAILED, 1).unwrap();
    fs::write(log.file(2), "").unwrap();
    let next = log.append(&FAILED, 2).unwrap();
    assert_eq!((next.number, next.prev_hash), (2, first.hash));
    assert_eq!(
        fs::read_to_string(log.file(2)).unwrap(),
        format!("{}\n", next.line().unwrap())
    );
    assert_eq!(log.verify().unwrap().entries, 2);
}

#[test]
fn an_empty_first_file_takes_the_first_entry() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    fs::create_dir_all(log.dir()).unwrap();
    fs::write(log.file(1), "").unwrap();

    let first = log.append(&FAILED, 0).unwrap();

    assert_eq!((first.number, first.prev_hash), (1, Digest::ZERO));
    assert_eq!(log.verify().unwrap().entries, 1);
}

#[test]
fn a_log_with_no_directory_holds_no_entry() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    assert_eq!(log.entries().unwrap(), Vec::new());
    let checked = log.verify().unwrap();
    assert_eq!((checked.files, checked.entries), (0, 0));
}

#[test]
fn other_files_in_the_directory_are_not_the_log() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 1).unwrap();
    fs::write(log.dir().join("notes.txt"), "x").unwrap();
    assert_eq!(log.verify().unwrap().files, 1);
}

#[test]
fn verify_names_the_entry_that_breaks_the_chain() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    for t in 0..3 {
        log.append(&FAILED, t).unwrap();
    }
    let text = fs::read_to_string(log.file(1)).unwrap();
    let broken = text.replacen("panic recovered", "panic recovereD", 1);
    fs::write(log.file(1), broken).unwrap();
    let e = log.verify().unwrap_err();
    assert_eq!(
        e.to_string(),
        "audit log audit-000001.jsonl line 1: hash does not match"
    );
}

#[test]
fn verify_refuses_entries_out_of_order_or_off_the_chain() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    let a = Entry::next(&FAILED, 1, 0, Digest::ZERO).unwrap();
    let skipped = Entry::next(&FAILED, 3, 0, a.hash).unwrap();
    fs::create_dir_all(log.dir()).unwrap();
    fs::write(
        log.file(1),
        format!("{}\n{}\n", a.line().unwrap(), skipped.line().unwrap()),
    )
    .unwrap();
    assert_eq!(
        log.verify().unwrap_err().to_string(),
        "audit log audit-000001.jsonl line 2: entry number out of order"
    );

    let off = Entry::next(&FAILED, 2, 0, Digest::ZERO).unwrap();
    fs::write(
        log.file(1),
        format!("{}\n{}\n", a.line().unwrap(), off.line().unwrap()),
    )
    .unwrap();
    assert_eq!(
        log.verify().unwrap_err().to_string(),
        "audit log audit-000001.jsonl line 2: previous hash is not the entry before"
    );
}

#[test]
fn verify_refuses_a_missing_file_and_an_empty_one_before_the_last() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 0).unwrap();
    fs::write(log.file(3), "").unwrap();
    assert_eq!(
        log.verify().unwrap_err().to_string(),
        "audit log audit-000002.jsonl: missing"
    );
    fs::write(log.file(2), "").unwrap();
    assert_eq!(
        log.verify().unwrap_err().to_string(),
        "audit log audit-000002.jsonl: empty but not the last file"
    );
    assert_eq!(
        log.append(&FAILED, 1).unwrap_err().to_string(),
        "audit log audit-000002.jsonl: empty but not the last file"
    );
}

#[test]
fn a_file_that_does_not_start_the_log_must_not_start_the_chain() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    fs::create_dir_all(log.dir()).unwrap();
    let late = Entry::next(&FAILED, 1, 0, Digest::ZERO).unwrap();
    fs::write(log.file(2), format!("{}\n", late.line().unwrap())).unwrap();
    assert_eq!(
        log.verify().unwrap_err().to_string(),
        "audit log audit-000001.jsonl: missing"
    );
}

#[test]
fn a_held_lock_makes_the_append_busy_after_its_deadline() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 0).unwrap();
    let held = fs::File::open(log.dir().join("lock")).unwrap();
    held.try_lock().unwrap();
    let e = log.append(&FAILED, 1).unwrap_err();
    assert!(matches!(e, AuditError::Busy { .. }), "{e:?}");
    drop(held);
    log.append(&FAILED, 2).unwrap();
}

#[test]
fn a_directory_that_cannot_be_made_or_read_is_an_io_failure() {
    let dir = TempDir::new().unwrap();
    let blocker = dir.path().join("audit");
    fs::write(&blocker, "a file").unwrap();
    let log = Log::new(blocker.join("inner"));
    assert!(matches!(log.append(&FAILED, 0), Err(AuditError::Io { .. })));
    let log = Log::new(blocker);
    assert!(matches!(log.entries(), Err(AuditError::Io { .. })));
}

#[test]
fn a_log_file_that_is_a_directory_cannot_be_read() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    fs::create_dir_all(log.file(1)).unwrap();
    assert!(matches!(log.entries(), Err(AuditError::Io { .. })));
    assert!(matches!(log.append(&FAILED, 0), Err(AuditError::Io { .. })));
}

#[test]
fn a_lock_that_cannot_be_opened_is_an_io_failure() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    fs::create_dir_all(log.dir().join("lock")).unwrap();
    assert!(matches!(log.append(&FAILED, 0), Err(AuditError::Io { .. })));
}

#[test]
fn a_copy_of_the_log_holds_every_entry_and_verifies() {
    let dir = TempDir::new().unwrap();
    let source = log(&dir);
    source.append(&FAILED, 1).unwrap();
    source.append(&IGNORED, 2).unwrap();
    let dest = dir.path().join("copy");

    source.copy_to(&dest, &source.extent().unwrap()).unwrap();

    let copy = Log::new(dest.clone());
    assert_eq!(copy.entries().unwrap(), source.entries().unwrap());
    assert_eq!(copy.verify().unwrap().entries, 2);
    assert!(!dest.join(LOCK).exists());
    #[cfg(unix)]
    assert_eq!((mode(&dest), mode(&copy.file(1))), (0o700, 0o600));
}

#[test]
fn a_copy_of_a_log_that_was_never_written_is_empty() {
    let dir = TempDir::new().unwrap();
    let source = log(&dir);
    let dest = dir.path().join("copy");

    source.copy_to(&dest, &source.extent().unwrap()).unwrap();

    assert_eq!(Log::new(dest).verify().unwrap().entries, 0);
    assert!(!source.dir().exists());
}

#[test]
fn a_copy_into_a_directory_that_cannot_be_made_names_it() {
    let dir = TempDir::new().unwrap();
    let source = log(&dir);
    source.append(&FAILED, 1).unwrap();
    let extent = source.extent().unwrap();
    let file = dir.path().join("file");
    fs::write(&file, "").unwrap();

    let e = source.copy_to(&file.join("copy"), &extent).unwrap_err();

    assert!(matches!(e, AuditError::Io { .. }), "{e}");
}

#[test]
fn a_copy_ends_where_the_log_reached_when_its_extent_was_taken() {
    let dir = TempDir::new().unwrap();
    let source = log(&dir);
    source.append(&FAILED, 1).unwrap();
    source.append(&IGNORED, 2).unwrap();
    let dest = dir.path().join("copy");

    let extent = source.extent().unwrap();
    let later = source.append(&FAILED, 3).unwrap();
    source.copy_to(&dest, &extent).unwrap();

    let copy = Log::new(dest);
    assert_eq!(later.number, 3);
    assert_eq!(copy.verify().unwrap().entries, 2);
}

#[test]
fn a_copy_holds_every_file_of_a_log_that_rotated() {
    let dir = TempDir::new().unwrap();
    let source = log(&dir);
    source.append(&FAILED, 1).unwrap();
    // An empty next file takes the next entry, as after a rotation.
    fs::write(source.file(2), "").unwrap();
    source.append(&IGNORED, 2).unwrap();
    let dest = dir.path().join("copy");

    source.copy_to(&dest, &source.extent().unwrap()).unwrap();

    let checked = Log::new(dest).verify().unwrap();
    assert_eq!((checked.files, checked.entries), (2, 2));
}

#[test]
fn a_copy_leaves_a_file_that_is_there_already_and_fails() {
    let dir = TempDir::new().unwrap();
    let source = log(&dir);
    source.append(&FAILED, 1).unwrap();
    let dest = Log::new(dir.path().join("copy"));
    fs::create_dir(dest.dir()).unwrap();
    fs::write(dest.file(1), "mine").unwrap();

    let e = source
        .copy_to(dest.dir(), &source.extent().unwrap())
        .unwrap_err();

    assert!(
        matches!(&e, AuditError::Io { path, .. } if *path == dest.file(1)),
        "{e}"
    );
    assert_eq!(fs::read_to_string(dest.file(1)).unwrap(), "mine");
}

#[test]
fn a_log_file_gone_since_the_extent_was_taken_fails_the_copy() {
    let dir = TempDir::new().unwrap();
    let source = log(&dir);
    source.append(&FAILED, 1).unwrap();
    let extent = source.extent().unwrap();
    fs::remove_file(source.file(1)).unwrap();

    let e = source
        .copy_to(&dir.path().join("copy"), &extent)
        .unwrap_err();

    assert!(
        matches!(&e, AuditError::Io { path, .. } if *path == source.file(1)),
        "{e}"
    );
}

/// The occurrence of the act at `seq` of one writer.
fn act(seq: u64, detail: &str) -> Occurrence<'_> {
    Occurrence::PrincipalAct {
        act: Address::new(WriterId::derive(&[7; 32]), Seq::new(seq).unwrap()),
        operation: "pin add",
        detail,
    }
}

#[test]
fn an_act_s_entry_is_appended_once_wherever_the_log_holds_it() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append_all_once(&[act(1, "pin added")], 1).unwrap();
    // The next entries go to a second file.
    let first = fs::read_to_string(log.file(1)).unwrap();
    while fs::metadata(log.file(1)).unwrap().len() < ROTATE_AT {
        let entries: String = std::iter::repeat_n((), 200)
            .scan(log.tail().unwrap().last.unwrap(), |last, ()| {
                *last = Entry::next(&FAILED, last.number + 1, 0, last.hash).unwrap();
                Some(format!("{}\n", last.line().unwrap()))
            })
            .collect();
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(log.file(1))
            .unwrap();
        file.write_all(entries.as_bytes()).unwrap();
    }
    log.append(&FAILED, 2).unwrap();
    assert!(log.file(2).exists());
    let held = log.entries().unwrap().len();

    log.append_all_once(&[act(1, "pin added")], 3).unwrap();
    assert_eq!(log.entries().unwrap().len(), held, "held already");
    assert!(fs::read_to_string(log.file(1)).unwrap().starts_with(&first));

    log.append_all_once(&[act(1, "pin edited")], 4).unwrap();
    log.append_all_once(&[act(2, "pin added")], 5).unwrap();
    assert_eq!(log.entries().unwrap().len(), held + 2, "two new entries");
}

#[test]
fn an_entry_that_notes_no_act_is_always_appended() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);

    log.append_all_once(&[FAILED], 1).unwrap();
    log.append_all_once(&[FAILED], 1).unwrap();

    assert_eq!(log.entries().unwrap().len(), 2);
}

/// The occurrence of a retention purge, `number` of the store, of `count`
/// prompt commitments.
fn purge(number: u64, count: u64) -> Occurrence<'static> {
    Occurrence::Purged {
        what: Erased::Count {
            count,
            what: "prompt commitments",
        },
        reason: "retention",
        by: "retention policy",
        behind: &["retention_policy.*.user"],
        act: None,
        number: Some(number),
        chosen: None,
        counter: Some(Counter::RetentionPurged),
    }
}

/// ADM-07, I6: two purges may erase as much under one policy, and each
/// has its entry; one appended again has not.
#[test]
fn a_numbered_purge_s_entries_are_appended_once_and_another_purge_s_beside_them() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    let first = [purge(1, 3), purge(1, 4)];
    log.append_all_once(&first[..1], 1).unwrap();

    log.append_all_once(&first, 2).unwrap();
    log.append_all_once(&first, 3).unwrap();
    log.append_all_once(&[purge(2, 3), purge(11, 3)], 4)
        .unwrap();

    let entries = log.entries().unwrap();
    let got: Vec<(u64, &str)> = entries.iter().map(|e| (e.time, &*e.detail)).collect();
    let said = |count, number| {
        format!(
            "purge of {count} prompt commitments (retention) by retention policy \
             retention_policy.*.user, as the store's purge {number}"
        )
    };
    let all = [said(3, 1), said(4, 1), said(3, 2), said(3, 11)];
    assert_eq!(
        got,
        [(1, &*all[0]), (2, &*all[1]), (4, &*all[2]), (4, &*all[3])]
    );
}

#[test]
fn a_log_owed_nothing_is_not_made_and_many_entries_are_each_appended_once() {
    let dir = TempDir::new().unwrap();
    let log = Log::new(dir.path().join("none"));
    log.append_all_once(&[], 1).unwrap();
    assert!(!log.dir().exists());
    let many: Vec<_> = (1..=AT_ONCE as u64 + 2).map(|n| purge(n, 1)).collect();

    log.append_all_once(&many[1..], 1).unwrap();
    log.append_all_once(&many, 2).unwrap();

    let entries = log.entries().unwrap();
    assert_eq!(entries.len(), many.len());
    assert!(
        entries
            .last()
            .unwrap()
            .detail
            .ends_with(", as the store's purge 1")
    );
}

#[test]
fn an_act_s_entry_waits_for_the_lock_no_longer_than_its_deadline() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 0).unwrap();
    let held = fs::File::open(log.dir().join("lock")).unwrap();
    held.try_lock().unwrap();

    let busy = log.append_all_once(&[act(1, "pin added")], 1).unwrap_err();

    assert!(matches!(busy, AuditError::Busy { .. }), "{busy}");
}

/// OPS-07: another process may append the entry between the search of the
/// log and the lock, in the file that was last or in one after it.
#[test]
fn a_second_search_finds_an_entry_the_last_file_or_a_later_one_took_since() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 1).unwrap();
    let acts = [
        act(1, "pin added"),
        act(2, "pin added"),
        act(3, "pin added"),
    ];
    let mut wanted = Wanted::new(&acts, 1).unwrap();
    let last = log.look_for(&mut wanted, 0).unwrap();
    assert_eq!((last, &wanted.held), (1, &vec![None; 3]));
    let first = log.append(&acts[0], 2).unwrap();
    let second = Entry::next(&acts[1], first.number + 1, 2, first.hash).unwrap();
    fs::write(log.file(2), format!("{}\n", second.line().unwrap())).unwrap();

    assert_eq!(log.look_for(&mut wanted, last).unwrap(), 2);

    assert_eq!(wanted.held, [Some(1), Some(2), None]);
}

/// I9: a search ends once it found every entry, newest file first.
#[test]
fn a_search_reads_no_older_file_once_it_found_every_entry() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    fs::create_dir_all(log.dir()).unwrap();
    fs::write(log.file(1), b"\xff\n").unwrap();
    let acts = [act(1, "pin added"), act(2, "pin added")];
    let entry = Entry::next(&acts[0], 1, 1, Digest::ZERO).unwrap();
    fs::write(log.file(2), format!("{}\n", entry.line().unwrap())).unwrap();
    let mut found = Wanted::new(&acts[..1], 1).unwrap();
    let mut lacks_one = Wanted::new(&acts, 1).unwrap();

    assert_eq!(log.look_for(&mut found, 0).unwrap(), 2);

    assert_eq!(found.held, [Some(2)]);
    assert!(log.look_for(&mut lacks_one, 0).is_err(), "it reads file 1");
}
