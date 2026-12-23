use std::fs;

use testkit::TempDir;

use super::*;

#[test]
fn each_count_is_appended_with_its_entry_and_reason() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("store/counts.log");
    let counts = [
        Counted {
            entry: Digest::of(b"one"),
            event: Event::NotKept(NotKept::Watch("earlier-build".to_owned())),
        },
        Counted {
            entry: Digest::of(b"two"),
            event: Event::Refused(Refusal::Undeclared),
        },
        Counted {
            entry: Digest::of(b"one"),
            event: Event::Stopped(Stop::PassAfterFailure),
        },
    ];
    for counted in &counts {
        append(&path, counted).unwrap();
    }
    assert_eq!(read(&path).unwrap(), counts.map(Some));
}

#[test]
fn a_line_that_does_not_parse_reads_as_none() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("counts.log");
    fs::write(&path, "torn\n").unwrap();
    assert_eq!(read(&path).unwrap(), [None]);
}

#[test]
fn no_log_counts_nothing_and_a_log_that_cannot_be_used_is_an_error() {
    let dir = TempDir::new().unwrap();
    assert!(read(&dir.path().join("none")).unwrap().is_empty());
    assert!(read(dir.path()).is_err());
    let counted = Counted {
        entry: Digest::of(b"e"),
        event: Event::Corrupt,
    };
    assert!(append(dir.path(), &counted).is_err());
    fs::write(dir.path().join("plain"), "").unwrap();
    assert!(append(&dir.path().join("plain/counts.log"), &counted).is_err());
}
