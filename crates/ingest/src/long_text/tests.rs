use std::io::{Read, Seek, SeekFrom};

use record::digest::Digest;
use testkit::TempDir;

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
    assert!(head.text.len() > DEFAULT_CAP && whole.text.starts_with(&head.text));
    let mut spooled = String::new();
    text.file().seek(SeekFrom::Start(0)).unwrap();
    text.file().read_to_string(&mut spooled).unwrap();
    assert_eq!(spooled, whole.text);
    let comparable = text.comparable().unwrap();
    assert!(comparable.len() < 10_000 && comparable.starts_with("{\"a\":\""));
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
