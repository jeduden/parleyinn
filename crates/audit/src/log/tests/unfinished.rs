//! A log whose last append was cut short (OPS-02): it keeps what was
//! written, continues in its next file and notes it there.

use super::*;

/// The unfinished entry the log's file `n` keeps.
fn kept(log: &Log, n: u32) -> UnfinishedEntry {
    let bytes = fs::read(log.file(n)).unwrap();
    let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);

    UnfinishedEntry::of(n, &bytes[whole..]).unwrap()
}

/// Writes `bytes` after what file `n` holds, or as all of it.
fn write_on(log: &Log, n: u32, bytes: &[u8]) {
    fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(log.file(n))
        .and_then(|mut file| file.write_all(bytes))
        .unwrap();
}

/// The last entries of the log are the note of `unfinished`, then
/// `FAILED`'s, and the whole log checks.
fn assert_continued(log: &Log, unfinished: &[UnfinishedEntry]) {
    let entries = log.entries().unwrap();
    let [.., note, last] = &entries[..] else {
        panic!("{entries:?}");
    };
    assert!(note.notes(unfinished), "{note:?}");
    assert_eq!(last.operation, "hook SessionStart");
    assert_eq!(log.verify().unwrap().entries, entries.len() as u64);
}

#[test]
fn an_entry_cut_at_any_byte_stays_and_the_log_continues_in_its_next_file() {
    let line = {
        let dir = TempDir::new().unwrap();
        let log = log(&dir);
        log.append(&FAILED, 1).unwrap();
        log.append(&FAILED, 2).unwrap().line().unwrap()
    };
    for cut in 1..=line.len() {
        let dir = TempDir::new().unwrap();
        let log = log(&dir);
        log.append(&FAILED, 1).unwrap();
        write_on(&log, 1, &line.as_bytes()[..cut]);
        let before = fs::read(log.file(1)).unwrap();

        let next = log.append(&FAILED, 3).unwrap();

        assert_eq!(next.number, 3, "cut at {cut}: the note comes first");
        assert_eq!(fs::read(log.file(1)).unwrap(), before, "cut at {cut}");
        assert_eq!(mode(&log.file(2)), 0o600);
        assert_continued(&log, &[kept(&log, 1)]);
    }
}

#[test]
fn a_first_entry_cut_short_is_noted_by_the_log_s_first_whole_one() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    fs::create_dir_all(log.dir()).unwrap();
    write_on(&log, 1, b"{\"counter\":\"hook");

    log.append(&FAILED, 1).unwrap();

    assert_eq!(log.entries().unwrap()[0].number, 1);
    assert_continued(&log, &[kept(&log, 1)]);
}

#[test]
fn a_note_cut_short_itself_is_noted_with_what_it_was_to_note() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 1).unwrap();
    for n in 1..=3 {
        write_on(&log, n, b"{\"counter\":\"audit_ent");
    }

    log.append(&FAILED, 2).unwrap();

    assert!(log.file(4).exists() && !log.file(5).exists());
    assert_continued(&log, &[kept(&log, 1), kept(&log, 2), kept(&log, 3)]);
}

#[test]
fn an_entry_cut_short_after_the_note_is_noted_alone() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 1).unwrap();
    write_on(&log, 1, b"{");
    log.append(&FAILED, 2).unwrap();
    let whole = fs::read(log.file(2)).unwrap();
    fs::write(log.file(2), &whole[..whole.len() - 9]).unwrap();

    log.append(&FAILED, 3).unwrap();

    assert_continued(&log, &[kept(&log, 2)]);
}

#[test]
fn an_empty_file_after_an_unfinished_entry_takes_the_note() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 1).unwrap();
    write_on(&log, 1, b"{\"count");
    write_on(&log, 2, b"");

    log.append(&FAILED, 2).unwrap();

    assert!(!log.file(3).exists());
    assert_continued(&log, &[kept(&log, 1)]);
}

#[test]
fn what_a_power_cut_leaves_is_kept_whatever_its_bytes() {
    for bytes in [&[0_u8; 64][..], b"{\"detail\":\"\xc3", b"\xff\xfe"] {
        let dir = TempDir::new().unwrap();
        let log = log(&dir);
        log.append(&FAILED, 1).unwrap();
        write_on(&log, 1, bytes);

        log.append(&FAILED, 2).unwrap();

        assert_continued(&log, &[kept(&log, 1)]);
    }
}

#[test]
fn a_line_that_ends_but_holds_no_entry_is_never_taken_for_an_unfinished_one() {
    for (line, why) in [
        (&b"{\"count\n"[..], "audit-000001.jsonl line 2: not JSON"),
        (b"\xff\n", "audit-000001.jsonl: not UTF-8"),
    ] {
        let dir = TempDir::new().unwrap();
        let log = log(&dir);
        log.append(&FAILED, 1).unwrap();
        write_on(&log, 1, line);

        let refused = format!("audit log {why}");
        assert_eq!(log.append(&FAILED, 2).unwrap_err().to_string(), refused);
        assert_eq!(log.entries().unwrap_err().to_string(), refused);
        assert!(!log.file(2).exists());
    }
}

#[test]
fn a_line_break_with_a_carriage_return_breaks_the_log() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    let line = log.append(&FAILED, 1).unwrap().line().unwrap();
    fs::write(log.file(1), format!("{line}\r\n")).unwrap();

    let refused = "audit log audit-000001.jsonl line 1: not canonical JSON";
    assert_eq!(log.verify().unwrap_err().to_string(), refused);
    assert_eq!(log.append(&FAILED, 2).unwrap_err().to_string(), refused);
}

#[test]
fn an_unfinished_entry_at_the_end_fails_the_check_yet_the_whole_ones_read() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    let first = log.append(&FAILED, 1).unwrap();
    write_on(&log, 1, b"{\"count");

    let contents = log.contents().unwrap();

    assert_eq!(contents.entries, vec![first]);
    assert_eq!(contents.unfinished, vec![kept(&log, 1)]);
    assert_eq!(
        log.verify().unwrap_err().to_string(),
        "audit log audit-000001.jsonl: ends in an unfinished entry, which the next audit entry notes"
    );
    log.append(&FAILED, 2).unwrap();
    assert_eq!(log.contents().unwrap().unfinished, Vec::new());
}

#[test]
fn a_changed_unfinished_entry_no_longer_matches_its_note() {
    for change in [&b"{\"coumt"[..], b"{\"coun", b"{\"count\"", b""] {
        let dir = TempDir::new().unwrap();
        let log = log(&dir);
        log.append(&FAILED, 1).unwrap();
        let whole = fs::read(log.file(1)).unwrap();
        write_on(&log, 1, b"{\"count");
        log.append(&FAILED, 2).unwrap();

        fs::write(log.file(1), [&whole[..], change].concat()).unwrap();

        let why = if change.is_empty() {
            "notes an unfinished entry the log does not keep"
        } else {
            "does not note the unfinished entry before it"
        };
        assert_eq!(
            log.verify().unwrap_err().to_string(),
            format!("audit log audit-000002.jsonl line 1: {why}")
        );
    }
}

#[test]
fn an_entry_after_an_unfinished_one_must_note_it() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    let first = log.append(&FAILED, 1).unwrap();
    write_on(&log, 1, b"{\"count");
    let next = Entry::next(&FAILED, 2, 2, first.hash).unwrap();
    write_on(&log, 2, format!("{}\n", next.line().unwrap()).as_bytes());

    assert_eq!(
        log.entries().unwrap_err().to_string(),
        "audit log audit-000002.jsonl line 1: does not note the unfinished entry before it"
    );
}

#[test]
fn an_act_s_entry_that_lacks_only_its_line_break_is_written_again() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 1).unwrap();
    log.append_all_once(&[act(1, "pin added")], 2).unwrap();
    let whole = fs::read(log.file(1)).unwrap();
    fs::write(log.file(1), &whole[..whole.len() - 1]).unwrap();

    log.append_all_once(&[act(1, "pin added")], 3).unwrap();
    log.append_all_once(&[act(1, "pin added")], 4).unwrap();

    let entries = log.entries().unwrap();
    assert_eq!(entries.iter().filter(|e| e.act.is_some()).count(), 1);
    assert_eq!(log.verify().unwrap().entries, 3);
}

#[test]
fn the_files_before_a_new_one_are_flushed_and_no_other_append_flushes() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 1).unwrap();
    assert_eq!(log.tail().unwrap().before, Vec::<u32>::new());
    write_on(&log, 1, b"{");
    assert_eq!(log.tail().unwrap().before, vec![1]);
    write_on(&log, 2, b"{");
    write_on(&log, 3, b"");

    let tail = log.tail().unwrap();

    assert_eq!((tail.file, tail.before), (3, vec![2, 1]));
}

#[test]
fn a_new_file_is_written_only_after_the_files_before_it_are_flushed() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 1).unwrap();
    write_on(&log, 1, b"{");

    let refused = log.add_after((&FAILED, &[]), 2, |before| {
        assert_eq!(before, [1]);
        assert!(!log.file(2).exists());
        Err(broken(1, 0, "not flushed"))
    });
    assert!(refused.is_err());
    assert!(!log.file(2).exists(), "nothing is written");

    log.append(&FAILED, 3).unwrap();
    assert_continued(&log, &[kept(&log, 1)]);
    log.add_after((&FAILED, &[]), 4, |_| panic!("the file is not new"))
        .unwrap();
}

#[test]
fn a_full_file_is_flushed_before_the_next_one_is_written() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    let mut last = log.append(&FAILED, 0).unwrap();
    let mut text = String::new();
    while (text.len() as u64) < ROTATE_AT {
        last = Entry::next(&FAILED, last.number + 1, 0, last.hash).unwrap();
        text.push_str(&format!("{}\n", last.line().unwrap()));
    }
    write_on(&log, 1, text.as_bytes());
    let mut flushed = Vec::new();

    let (_, file) = log
        .add_after((&FAILED, &[]), 1, |before| {
            flushed.extend_from_slice(before);
            Ok(())
        })
        .unwrap();

    assert_eq!((file, flushed), (2, vec![1]));
}

#[test]
fn an_entry_still_being_written_is_not_taken_for_an_unfinished_one() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    let first = log.append(&FAILED, 1).unwrap();
    let next = Entry::next(&FAILED, 2, 2, first.hash).unwrap();
    let line = format!("{}\n", next.line().unwrap());
    let (begun, rest) = line.as_bytes().split_at(20);
    let held = log.lock().unwrap();
    write_on(&log, 1, begun);

    let busy = log.contents().unwrap_err();
    assert!(matches!(busy, AuditError::Busy { .. }), "{busy}");

    write_on(&log, 1, rest);
    drop(held);
    assert_eq!(log.verify().unwrap().entries, 2);
}

#[test]
fn a_copy_that_ends_in_an_unfinished_entry_is_read_with_no_lock_made() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);
    log.append(&FAILED, 1).unwrap();
    write_on(&log, 1, b"{");
    let copy = Log::new(dir.path().join("copy"));
    log.copy_to(copy.dir(), &log.extent().unwrap()).unwrap();

    assert_eq!(copy.contents().unwrap().unfinished, [kept(&log, 1)]);
    assert!(!copy.dir().join("lock").exists());
}

#[test]
fn a_file_that_cannot_be_flushed_is_an_io_failure() {
    let dir = TempDir::new().unwrap();
    let log = log(&dir);

    assert!(matches!(log.flush_all(&[1]), Err(AuditError::Io { .. })));
    assert!(matches!(log.flush_all(&[]), Err(AuditError::Io { .. })));
}
