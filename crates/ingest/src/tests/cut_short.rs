//! An ingest a purge or a failure cuts short part way: what it recorded
//! until then stays, with its prompt matches and its counts, and the
//! next read goes on from there (SEC-31, REC-03, I6).

use super::*;
use record::event::EventKind;
use store::Store;
use testkit::TempDir;

use super::completions::background_end;
use super::resume_and_forks::{forked, observe_prompt, observe_start, typed};

/// Has the store count a purge once `when` happens to `table`. That
/// count is all an ingest reads of a purge another command makes between
/// two of its transactions, and a trigger can make no real one there. The
/// tests of recall results make a real one, before the first of them.
fn counting_a_purge(home: &Home, table: &str, when: &str) {
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute_batch(&format!(
            "INSERT OR IGNORE INTO meta (key, value) VALUES ('purges', '0');
             CREATE TRIGGER purging AFTER INSERT ON {table} {when}
             BEGIN UPDATE meta SET value = value + 1 WHERE key = 'purges'; END"
        ))
        .unwrap();
}

/// Has the store refuse an event `when` it is inserted.
fn refusing(home: &Home, when: &str) {
    rusqlite::Connection::open(home.store())
        .unwrap()
        .execute_batch(&format!(
            "CREATE TRIGGER refusing BEFORE INSERT ON events WHEN {when}
             BEGIN SELECT RAISE(ABORT, 'refused'); END"
        ))
        .unwrap();
}

/// A harness session `s1` whose first line is the prompt its hook
/// observations commit to, and whose first and last of 150 lines hold a
/// secret; its transcript.
fn observed_session(dir: &TempDir, home: &Home) -> std::path::PathBuf {
    observe_start(home, "s1", false);
    observe_prompt(home, "s1", "p1", "hello", true);
    let secret = |n: usize| format!("{{\"n\":{n},\"t\":\"AKIA{}\"}}\n", "ABCDEFGHIJKLMNOP");
    let plain = |n: usize| format!("{{\"n\":{n}}}\n");
    let text: String = [typed("hello", "p1", "typed"), secret(2)]
        .into_iter()
        .chain((3..150).map(plain))
        .chain([secret(150)])
        .collect();
    let path = dir.path().join("s1.jsonl");
    std::fs::write(&path, text).unwrap();

    path
}

/// What an ingest that stopped part way says of it.
struct Stopped {
    report: Box<Ingested>,
    lines: usize,
    source: Box<IngestError>,
    other_failures: Vec<IngestError>,
}

fn stopped(read: Result<Ingested, IngestError>) -> Stopped {
    match read {
        Err(IngestError::Partial {
            report,
            lines,
            source,
            other_failures,
        }) => Stopped {
            report,
            lines,
            source,
            other_failures,
        },
        other => panic!("{other:?}"),
    }
}

/// How many events of one of `kinds` the store holds.
fn held(home: &Home, kinds: &[EventKind]) -> usize {
    let store = Store::open(&home.store()).unwrap();
    let seats = store.seats().unwrap().into_iter();

    seats
        .flat_map(|seat| store.log(seat.writer).unwrap())
        .filter(|e| kinds.contains(&e.link.header.kind))
        .count()
}

/// The kinds of an event that holds a line of a transcript.
const LINES: [EventKind; 2] = [EventKind::TranscriptLine, EventKind::UnparsedLine];

#[test]
fn a_purge_counted_between_two_transactions_loses_no_line_prompt_match_or_count() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = observed_session(&dir, &home);
    counting_a_purge(&home, "events", "WHEN NEW.seq = 50");

    let read = ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();

    assert_eq!((read.events, read.matched), (150, 1), "{read:?}");
    assert_eq!(read.read_again, 1, "the purge went first once");
    assert_eq!(read.redactions.len(), 2, "one before the purge, one after");
    assert_eq!(read.runs[0].events, 150);
    assert_eq!(held(&home, &LINES), 150);
    assert_eq!(held(&home, &[EventKind::PromptMatch]), 1);
}

/// REC-28: what a line's event leads to in the device seat is
/// recorded with the lines that landed, never again with the rest.
#[test]
fn a_purge_counted_after_a_repeated_and_a_background_end_line_records_one_event_of_each() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = transcript(&dir, &numbered("p", 1, 1));
    ingest_path(&home, &parent, &redactor(), &mut OsEntropy).unwrap();
    let path = dir.path().join("fork.jsonl");
    let lines = [
        numbered("f", 1, 1),
        background_end("toolu_1", true),
        numbered("f", 3, 150),
    ];
    std::fs::write(&path, lines.concat()).unwrap();
    counting_a_purge(&home, "events", "WHEN NEW.seq = 50");

    let read = ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();

    assert_eq!((read.events, read.references), (150, 1), "{read:?}");
    let once = [
        EventKind::RepeatReference,
        EventKind::RepeatOwner,
        EventKind::CompletionEvent,
    ];
    assert_eq!(once.map(|kind| held(&home, &[kind])), [1, 1, 1]);
    verifies(&home);
}

#[test]
fn a_purge_counted_as_a_rewritten_transcript_is_read_again_records_no_line_twice() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = transcript(&dir, "{\"n\":1}\n{\"n\":2}\n{\"n\":3}\n");
    ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();
    std::fs::write(&path, "{\"n\":1}\n{\"n\":2}\n{\"n\":30}\n{\"n\":4}\n").unwrap();
    counting_a_purge(&home, "transcript_sources", "");

    let read = ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();

    assert_eq!((read.events, read.generation), (2, 2), "{read:?}");
    assert_eq!(held(&home, &LINES), 5);
}

#[test]
fn a_failure_part_way_reports_what_was_recorded_with_its_prompt_match() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = observed_session(&dir, &home);
    refusing(&home, "NEW.seq = 120");

    let read = ingest_path(&home, &path, &redactor(), &mut OsEntropy);

    let Stopped {
        report,
        lines,
        other_failures,
        ..
    } = stopped(read);
    assert_eq!((report.events, lines, report.matched), (100, 150, 1));
    assert!(other_failures.is_empty(), "{other_failures:?}");
    assert_eq!(report.redactions.len(), 1, "the last line is not recorded");
    assert_eq!(report.runs[0].events, 100);
    // The hook observations wait for the ingest that records the rest.
    assert_eq!(report.observations, 0);
    assert_eq!(held(&home, &[EventKind::PromptMatch]), 1);
}

#[test]
fn a_failure_once_every_line_is_recorded_still_reports_them() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = observed_session(&dir, &home);
    refusing(&home, "NEW.kind = 'hook_observation'");

    let read = ingest_path(&home, &path, &redactor(), &mut OsEntropy);

    let Stopped { report, source, .. } = stopped(read);
    assert_eq!((report.events, report.matched), (150, 1));
    assert_eq!(report.redactions.len(), 2);
    assert!(source.to_string().contains("refused"), "{source}");
}

/// PRV-08, REC-28, REC-04: a line and what follows from it in the device
/// seat are recorded together or not at all, so the ingest after a
/// failure records both, once each.
#[test]
fn a_line_is_recorded_only_with_what_follows_from_it() {
    let follows = [
        (EventKind::PromptMatch, "prompt_match"),
        (EventKind::CompletionEvent, "completion_event"),
        (EventKind::RepeatOwner, "repeat_owner"),
    ];
    for (kind, name) in follows {
        let dir = TempDir::new().unwrap();
        let home = home(&dir);
        let parent = transcript(&dir, &numbered("p", 1, 1));
        ingest_path(&home, &parent, &redactor(), &mut OsEntropy).unwrap();
        observe_start(&home, "f", false);
        observe_prompt(&home, "f", "p1", "hello", true);
        let path = dir.path().join("f.jsonl");
        let lines = [
            numbered("f", 1, 1),
            typed("hello", "p1", "typed").replace("s1", "f"),
            background_end("toolu_1", true),
        ];
        std::fs::write(&path, lines.concat()).unwrap();
        let before = held(&home, &LINES);
        refusing(&home, &format!("NEW.kind = '{name}'"));

        let failed = ingest_path(&home, &path, &redactor(), &mut OsEntropy);

        let Stopped { report, source, .. } = stopped(failed);
        assert_eq!((report.events, report.matched), (0, 0), "{name}");
        assert_eq!(report.owners_chosen, 0, "{name}");
        assert!(source.to_string().contains("refused"), "{source}");
        assert_eq!(held(&home, &LINES), before, "{name}");
        rusqlite::Connection::open(home.store())
            .unwrap()
            .execute_batch("DROP TRIGGER refusing")
            .unwrap();

        let read = ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();

        assert_eq!((read.events, read.matched, read.owners_chosen), (3, 1, 1));
        assert_eq!(held(&home, &[kind]), 1, "{name}");
        verifies(&home);
    }
}

#[test]
fn a_live_ingest_cut_short_reports_the_hook_observations_it_recorded() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = observed_session(&dir, &home);
    counting_a_purge(&home, "events", "WHEN NEW.seq = 50");
    let mut seats = live::RunSeats::default();
    let mut read = || {
        let inputs = Inputs::default();
        let (redactor, entropy) = (redactor(), &mut OsEntropy);
        live::ingest_live(
            &home,
            &path,
            &redactor,
            &inputs,
            &mut seats,
            None,
            entropy,
            &|| false,
        )
    };

    let Stopped {
        report: first,
        source,
        ..
    } = stopped(read().map(Option::unwrap));
    let second = read().unwrap().unwrap();

    assert!(source.position_moved(), "{source}");
    let counts = |i: &Ingested| (i.events, i.observations, i.matched, i.redactions.len());
    assert_eq!(counts(&first), (100, 2, 1, 1));
    assert_eq!(counts(&second), (50, 0, 0, 1));
}

/// REC-04, I6: a release cut short part way leaves the hold in the store,
/// so the report says it stands.
#[test]
fn an_ingest_cut_short_says_the_hold_that_still_stands() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    transcript(&dir, &numbered("p", 1, 1));
    let fork = dir.path().join("fork.jsonl");
    std::fs::write(&fork, numbered("f", 1, 150)).unwrap();
    let ingest = |now| {
        let inputs = forked("fork", now);
        ingest_with(&home, &fork, &redactor(), &inputs, &mut OsEntropy)
    };
    assert!(ingest(1_000).unwrap().held);
    refusing(&home, "NEW.seq = 120");

    let Stopped { report, .. } = stopped(ingest(31_000));

    assert_eq!(report.events, 100);
    assert!(report.held && !report.hold_started, "{report:?}");
}
