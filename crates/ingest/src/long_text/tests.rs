use std::io::{Read, Seek, SeekFrom};

use record::digest::Digest;
use record::id::{RoomId, Seq, WriterId};
use serde_json::json;
use testkit::TempDir;

use record::id::Address;

use super::*;

const AWS: &str = "AKIAIOSFODNN7EXAMPLE";

fn redactor() -> Redactor {
    Redactor::new(&[]).unwrap().0
}

fn long(line: &str) -> Long {
    Long {
        offset: 0,
        length: line.len() as u64 + 1,
        digest: Digest::of(&[line.as_bytes(), b"\n"]),
        terminated: true,
    }
}

#[test]
fn a_long_line_is_redacted_into_a_spool_that_leaves_no_file() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    let line = format!("{{\"a\":\"{} {AWS}\"}}", "é".repeat(HEAD));
    std::fs::write(&path, format!("{line}\n")).unwrap();
    let spools = dir.path().join("spools");
    std::fs::create_dir(&spools).unwrap();

    let (mut text, head) = LongText::redact(&path, &spools, &long(&line), &redactor()).unwrap();

    let whole = redactor().redact_line(&line);
    assert_eq!(head.rules, whole.rules);
    assert!(head.text.len() > INDEXING_CAP && whole.text.starts_with(&head.text));
    let mut spooled = String::new();
    text.file().seek(SeekFrom::Start(0)).unwrap();
    text.file().read_to_string(&mut spooled).unwrap();
    assert_eq!(spooled, whole.text);
    let comparable = text.comparable().unwrap();
    assert_eq!(
        comparable,
        Skeleton::read(&mut spooled.as_bytes()).unwrap().text
    );
    assert!(comparable != spooled && comparable.contains("\\u0000cut:"));
    assert_eq!(std::fs::read_dir(&spools).unwrap().count(), 0);
}

#[test]
fn a_line_that_changed_or_a_spool_that_cannot_be_made_fails() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "abc\n").unwrap();

    let changed = LongText::redact(&path, dir.path(), &long("abd"), &redactor());
    let unspooled = LongText::redact(&path, &dir.path().join("none"), &long("abc"), &redactor());
    let unread = LongText::redact(
        &dir.path().join("none"),
        dir.path(),
        &long("a"),
        &redactor(),
    );

    assert!(matches!(changed, Err(IngestError::Changed { .. })));
    assert!(matches!(unspooled, Err(IngestError::Spool(_))));
    assert!(matches!(unread, Err(IngestError::Read { .. })));
}

#[test]
fn a_redaction_that_fails_is_said_as_a_change_only_when_the_line_changed() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    // Cut short since it was surveyed.
    std::fs::write(&path, "ab\n").unwrap();
    let changed = LongText::redact(&path, dir.path(), &long("abcd"), &redactor());
    // The bytes surveyed, which are no UTF-8.
    let bytes = b"ab\xff\n";
    std::fs::write(&path, bytes).unwrap();
    let same = Long {
        digest: Digest::of(&[bytes]),
        ..long("abc")
    };
    let unread = LongText::redact(&path, dir.path(), &same, &redactor());

    assert!(matches!(changed, Err(IngestError::Changed { .. })));
    assert!(matches!(
        unread,
        Err(IngestError::Read { source, .. }) if source.kind() == io::ErrorKind::InvalidData
    ));
}

#[test]
fn a_head_that_would_cut_a_character_ends_before_it() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    for pad in ["", "x"] {
        let line = format!("{{\"a\":\"{pad}{}\"}}", "é".repeat(HEAD));
        std::fs::write(&path, format!("{line}\n")).unwrap();

        let (_, head) = LongText::redact(&path, dir.path(), &long(&line), &redactor()).unwrap();

        assert!(line.starts_with(&head.text) && head.text.len() > INDEXING_CAP);
    }
}

#[test]
fn a_spool_takes_a_name_no_file_holds_and_gives_up_past_its_names() {
    let dir = TempDir::new().unwrap();
    for n in 0..NAMES {
        let name = format!(".spool-{}-{n}", std::process::id());
        std::fs::write(dir.path().join(name), "").unwrap();
    }

    let err = spool(dir.path()).unwrap_err();

    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
}

#[test]
fn a_spool_whose_first_name_is_taken_takes_the_next() {
    let dir = TempDir::new().unwrap();
    let taken = format!(".spool-{}-0", std::process::id());
    std::fs::write(dir.path().join(&taken), "other").unwrap();

    spool(dir.path()).unwrap();

    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(left.len(), 1, "its own name is gone, the other's stays");
}

#[test]
fn a_line_not_redacted_is_said_as_the_change_read_or_spool_that_failed() {
    let failed = || StreamError::Read(io::Error::other("no"));
    let path = Path::new("t.jsonl");

    assert!(matches!(
        unread(path, true, failed()),
        IngestError::Changed { .. }
    ));
    assert!(matches!(
        unread(path, false, failed()),
        IngestError::Read { .. }
    ));
    let full = StreamError::Write(io::Error::other("full"));
    assert!(matches!(
        unread(path, false, full),
        IngestError::Spool(e) if e.to_string() == "full"
    ));
}

/// SEC-31, I6: an envelope escaped too deep to read in pieces may name an
/// erased event, so its line counts as one that does.
#[test]
fn a_long_line_that_escapes_an_envelope_too_deep_to_tell_may_name_an_erased_event() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    let named = |key: &str, escapes: usize| {
        let line = json!({"a": "x".repeat(READ), key: "\\".repeat(escapes)}).to_string();
        std::fs::write(&path, format!("{line}\n")).unwrap();
        let redacted = LongText::redact(&path, dir.path(), &long(&line), &redactor());

        redacted.unwrap().0.names_any(&|_| Ok(false)).unwrap()
    };

    assert!(named("parinn_envelope", 300));
    assert!(!named("parinn_envelope", 200));
    assert!(!named("other", 300), "in no envelope");
}

/// SEC-31: one address held, one erased, each named in an item of its own.
#[test]
fn a_long_line_names_an_erased_event_only_when_an_envelope_does() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    let (writer, room) = (
        WriterId::derive(&[1; 32]),
        RoomId::derive(&[1; 32], &[1; 16]),
    );
    let at = |n| Address::new(writer, Seq::new(n).unwrap());
    let erased = |named: &BTreeSet<AddressRange>| match named {
        named if named.contains(&AddressRange::one(at(3))) => {
            Err(IngestError::Empty("store".into()))
        }
        named => Ok(named.contains(&AddressRange::one(at(2)))),
    };
    let named = |key: &str, seqs: &[u64]| {
        let item = |n: &u64| json!({"address": at(*n).full(&room)});
        let items: Vec<_> = seqs.iter().map(item).collect();
        // Past the first read of the spool.
        let line = json!({"a": "x".repeat(READ), "b": {"items": items}, key: 1}).to_string();
        std::fs::write(&path, format!("{line}\n")).unwrap();
        let redacted = LongText::redact(&path, dir.path(), &long(&line), &redactor());

        redacted.unwrap().0.names_any(&erased)
    };

    assert!(named("parinn_envelope", &[1, 2]).unwrap());
    assert!(!named("other", &[3]).unwrap(), "nothing is asked of it");
    assert!(!named("parinn_envelope", &[1]).unwrap());
    assert!(!named("other", &[1, 2]).unwrap(), "in no envelope");
    assert!(matches!(
        named("parinn_envelope", &[3]),
        Err(IngestError::Empty(_))
    ));
}

/// NFR-04: a line may name one event any number of times.
#[test]
fn a_long_line_asks_for_an_event_it_names_again_only_once_it_forgot_it() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("t.jsonl");
    let writer = WriterId::derive(&[1; 32]);
    let room = RoomId::derive(&[1; 32], &[1; 16]);
    let asked = |seqs: &mut dyn Iterator<Item = u64>| {
        let item = |n| {
            let address = Address::new(writer, Seq::new(n).unwrap()).full(&room);
            // Each in a piece of its own.
            json!({"address": address, "content": "x".repeat(if n == 1 { READ } else { 0 })})
        };
        let items: Vec<_> = seqs.map(item).collect();
        let line = json!({"items": items, "parinn_envelope": 1}).to_string();
        std::fs::write(&path, format!("{line}\n")).unwrap();
        let redacted = LongText::redact(&path, dir.path(), &long(&line), &redactor());
        let asked = std::cell::Cell::new(0);
        let erased = |named: &BTreeSet<AddressRange>| {
            asked.set(asked.get() + named.len());
            Ok(false)
        };
        assert!(!redacted.unwrap().0.names_any(&erased).unwrap());
        asked.get()
    };

    assert_eq!(asked(&mut [1, 1, 2, 1].into_iter()), 2);
    let many = ASKED as u64 + 1;
    assert_eq!(asked(&mut (1..=many)), ASKED + 1);
    assert!(asked(&mut (1..=many).chain([1, 1, 1])) > ASKED + 1);
}
