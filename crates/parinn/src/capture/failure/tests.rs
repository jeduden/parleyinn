//! The capture failures an MCP server counts instead of passing over
//! (REC-13, I6).

use key::random::OsEntropy;
use redaction::Redactor;

use super::tests::{Fixture, HARNESS, line};
use super::*;

#[test]
fn a_sibling_transcript_a_live_ingest_could_not_read_is_counted() {
    let f = Fixture::new();
    let other = f.projects().join("other.jsonl");
    std::fs::write(&other, line(1, None)).unwrap();
    let mut ingested = ingest::ingest_path(
        &f.home,
        &other,
        &Redactor::new(&[]).unwrap().0,
        &mut OsEntropy,
    )
    .unwrap();
    ingested.unread_sources = vec![ingest::UnreadSource {
        name: "sibling".to_owned(),
        why: "not a regular file".to_owned(),
    }];

    f.running(None, None).audit_ingested(&ingested);

    assert_eq!(f.counted(), ["ingest_source_unread"]);
}

#[test]
fn a_transcript_that_cannot_be_scanned_is_audited_once_and_read_again() {
    let f = Fixture::new();
    std::fs::write(f.main(), line(1, Some("toolu_m"))).unwrap();
    let redactor = Redactor::new(&[]).unwrap().0;
    ingest::ingest_path(&f.home, &f.main(), &redactor, &mut OsEntropy).unwrap();
    std::fs::remove_file(f.main()).unwrap();
    std::fs::create_dir(f.main()).unwrap();
    let mut running = f.running(Some(HARNESS), None);
    running.transcripts.insert(f.main(), 0);

    running.read_line_fields(&f.main(), &|| false);
    running.read_line_fields(&f.main(), &|| false);

    assert_eq!(f.counted(), ["live_ingest_failed"]);
    assert_eq!(running.transcripts.get(&f.main()), Some(&0));

    std::fs::remove_dir(f.main()).unwrap();
    std::fs::write(f.main(), line(1, Some("toolu_m"))).unwrap();
    running.read_line_fields(&f.main(), &|| false);
    assert!(running.unscanned.is_empty());
    assert_eq!(f.shared.runs_of("toolu_m").len(), 1);
}

#[test]
fn a_store_that_does_not_open_leaves_a_transcript_unscanned_audited_once_until_it_does() {
    let f = Fixture::new();
    std::fs::write(f.main(), line(1, Some("toolu_m"))).unwrap();
    let mut running = f.running(Some(HARNESS), None);
    running.transcripts.insert(f.main(), 0);
    f.home.create().unwrap();
    drop(Store::open(&f.home.store()).unwrap());
    running.read_line_fields(&f.main(), &|| false);
    assert_eq!(f.counted(), Vec::<String>::new(), "not in the store yet");
    let redactor = Redactor::new(&[]).unwrap().0;
    ingest::ingest_path(&f.home, &f.main(), &redactor, &mut OsEntropy).unwrap();
    let away = f.home.store().with_file_name("away");
    let fail = |running: &mut Running| {
        std::fs::rename(f.home.store(), &away).unwrap();
        std::fs::create_dir(f.home.store()).unwrap();
        for _ in 0..2 {
            assert!(!running.read_line_fields(&f.main(), &|| false));
        }
        std::fs::remove_dir(f.home.store()).unwrap();
        std::fs::rename(&away, f.home.store()).unwrap();
    };

    fail(&mut running);
    assert_eq!(f.counted(), ["live_ingest_failed"]);
    running.read_line_fields(&f.main(), &|| false);
    assert_eq!(f.shared.runs_of("toolu_m").len(), 1);

    // With no line left to scan, a store that reads again ends it too.
    fail(&mut running);
    running.read_line_fields(&f.main(), &|| false);
    fail(&mut running);
    assert_eq!(f.counted(), ["live_ingest_failed"; 3]);
}

#[test]
fn a_transcript_that_cannot_be_read_to_its_end_is_left_short() {
    let f = Fixture::new();
    std::fs::create_dir(f.main()).unwrap();
    let home = f.home.clone();
    let names = remainders(&home, [f.main()].iter());
    assert_eq!(names, [stem(&f.main())]);
}

#[test]
fn a_transcript_that_is_gone_leaves_no_remainder() {
    let f = Fixture::new();
    std::fs::create_dir(f.main()).unwrap();
    let gone = f.projects().join("gone.jsonl");
    let home = f.home.clone();
    let names = remainders(&home, [gone, f.main()].iter());
    assert_eq!(names, [stem(&f.main())]);
}

/// What a live ingest recorded before a purge, or a failure of the
/// store, cut it short is audited then: the next read goes on past it.
#[test]
fn what_a_live_ingest_cut_short_recorded_is_audited() {
    let purge = "UPDATE meta SET value = value + 1 WHERE key = 'purges'";
    let refuse = "SELECT RAISE(ABORT, 'refused')";
    let failed = "live_ingest_failed";
    let cases = [
        ("AFTER", 50, purge, false, &["redactions"][..]),
        ("BEFORE", 120, refuse, false, &["redactions", failed]),
        ("AFTER", 50, purge, true, &["redactions", failed]),
        ("BEFORE", 120, refuse, true, &["redactions", failed, failed]),
    ];
    for (moment, seq, does, other_failure, counted) in cases {
        let f = Fixture::new();
        Store::open(&f.home.store()).unwrap();
        rusqlite::Connection::open(f.home.store())
            .unwrap()
            .execute_batch(&format!(
                "INSERT OR IGNORE INTO meta (key, value) VALUES ('purges', '0');
                 CREATE TRIGGER cutting {moment} INSERT ON events WHEN NEW.seq = {seq}
                 BEGIN {does}; END"
            ))
            .unwrap();
        let secret = line(1, None).replace("\"1\"", "\"AKIAABCDEFGHIJKLMNOP\"");
        let rest = (2..=150).map(|n| line(n, None));
        std::fs::write(
            f.main(),
            [secret].into_iter().chain(rest).collect::<String>(),
        )
        .unwrap();
        let mut running = f.running(Some(HARNESS), None);
        let mut read = ingest_live(
            &f.home,
            &f.main(),
            &Redactor::new(&[]).unwrap().0,
            &ingest::Inputs::default(),
            &mut running.seats,
            None,
            &mut OsEntropy,
            &|| false,
        )
        .unwrap_err();
        if let (true, IngestError::Partial { other_failures, .. }) = (other_failure, &mut read) {
            other_failures.push(IngestError::Empty(f.main()));
        }

        running.ends.due = false;
        let missed = running.failed(&f.main(), &read);

        assert_eq!(f.counted(), counted, "{read}");
        // One cut short by a purge is read again: that is no failure.
        let cut = usize::from(does == purge);
        let mut causes = read.causes().split_off(cut);
        // What failed beside the read is audited before what stopped it.
        causes.reverse();
        assert_eq!(f.details(failed), causes);
        assert!(missed, "the next read takes the lines left");
        assert!(running.ends.due, "the lines recorded may end a run");
    }
}

/// A transcript's name as a remainder is told: its file stem.
fn stem(path: &std::path::Path) -> String {
    path.file_stem().unwrap().to_string_lossy().into_owned()
}
