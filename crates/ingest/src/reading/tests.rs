use super::*;
use key::random::OsEntropy;
use testkit::TempDir;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

#[test]
fn a_failed_lookup_of_the_gaps_is_said_beside_the_ingest_not_as_its_failure() {
    let gap = store::IndexGap {
        writer: writer(1),
        class: store::GapClass::WriterUnindexed,
    };

    assert_eq!(gaps(Ok(vec![gap])), (vec![gap], None));
    assert_eq!(
        gaps(Err(store::StoreError::NoIndex)),
        (
            Vec::new(),
            Some("the store has no search index: open it for writing once".to_owned())
        )
    );
}

#[test]
fn an_error_is_said_with_each_cause_behind_it() {
    let io = std::io::Error::new(std::io::ErrorKind::NotFound, "no such file");
    let failed = store::StoreError::Io(io);

    let said = with_causes(&failed);

    assert!(said.starts_with(&failed.to_string()), "{said}");
    assert!(said.ends_with("no such file"), "{said}");
}

#[test]
fn a_transaction_holds_one_writer_s_consecutive_lines() {
    let (a, b) = (writer(1), writer(2));
    let ends = [
        (a, false, 1),
        (a, true, 2),
        (a, false, 3),
        (b, false, 4),
        (a, false, 5),
    ];

    assert_eq!(transactions(&ends, &BTreeSet::new()), [0..3, 3..4, 4..5]);
    assert!(transactions(&[], &BTreeSet::new()).is_empty());
}

#[test]
fn a_transaction_starts_at_each_index_an_observation_lands_before() {
    let ends: Vec<_> = (0..5).map(|i| (writer(1), false, i)).collect();

    assert_eq!(
        transactions(&ends, &BTreeSet::from([2, 4])),
        [0..2, 2..4, 4..5]
    );
}

#[test]
fn a_transaction_holds_at_most_a_batch() {
    let ends: Vec<_> = (0..250).map(|i| (writer(1), false, i)).collect();

    assert_eq!(
        transactions(&ends, &BTreeSet::new()),
        [0..100, 100..200, 200..250]
    );
}

#[test]
fn a_source_continues_while_its_consumed_prefix_stands_its_purged_lines_zeroed() {
    let dir = testkit::TempDir::new().unwrap();
    // The source holding `text`, surveyed two bytes at a time.
    let holds = |source: &Source, text: &str| {
        let path = dir.path().join("a.jsonl");
        std::fs::write(&path, text).unwrap();
        continues(
            source,
            &Survey::of(&path, 2, u64::MAX, &|| false).unwrap(),
            &|| false,
        )
        .unwrap()
    };
    let mut source = Source {
        id: 1,
        path: "/t/a.jsonl".to_owned(),
        generation: 1,
        directory: "/t".to_owned(),
        position: Position {
            offset: 2,
            prefix: record::digest::Digest::of(&[b"a\n"]),
            lines: 1,
            seen: 2,
        },
        purged: Vec::new(),
        held_since: None,
        lost: false,
        marked_at: 0,
    };

    assert!(holds(&source, "a\nc"));
    assert!(!holds(&source, "x\nc"));
    assert!(!holds(&source, "a"));
    assert_eq!(as_index(3), 3);

    // A purge zeroed the bytes of the second line: the file still holds
    // them, and they count as zeros.
    source.purged = vec![store::source::Span {
        offset: 1,
        length: 1,
    }];
    source.position.prefix = record::digest::Digest::of(&[b"a\0"]);
    assert!(holds(&source, "a\nc"));
    assert!(!holds(&source, "x\nc"));
}

#[test]
fn a_run_whose_writer_has_no_seat_is_corrupt() {
    let err = no_seat(writer(1));

    assert!(err.to_string().contains("has no seat"), "{err}");
}

fn home(dir: &testkit::TempDir) -> Home {
    Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap()
}

fn redactor() -> Redactor {
    Redactor::new(&[]).unwrap().0
}

fn transcript(dir: &testkit::TempDir, text: &str) -> std::path::PathBuf {
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, text).unwrap();
    path
}

fn numbered(session: &str, from: u64, to: u64) -> String {
    (from..=to)
        .map(|n| {
            format!(
                "{}\n",
                serde_json::json!({"type": "x", "uuid": format!("u{n}"), "sessionId": session, "n": n})
            )
        })
        .collect()
}

/// Erases the content of the first `count` events of `writer`, as a
/// purge does: the rows and their places stay.
fn purged(home: &Home, writer: record::id::WriterId, count: u64) {
    let mut store = Store::open(&home.store()).unwrap();
    let device = administration::node::Node::find(home, &store)
        .unwrap()
        .device_writer();
    let erase = store::Erase {
        writer,
        first: record::id::Seq::FIRST,
        last: record::id::Seq::new(count).unwrap(),
    };
    store.purge(device, &[], &[erase]).unwrap();
}

#[test]
fn a_line_whose_uuid_names_a_purged_event_is_refused_and_ingest_moves_past_it() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = transcript(&dir, &numbered("p", 1, 5));
    let fork = dir.path().join("fork.jsonl");
    let mut text = numbered("f", 1, 3);
    text.push_str(&numbered("f", 100, 101));
    std::fs::write(&fork, text).unwrap();
    let owner = crate::ingest_path(&home, &parent, &redactor(), &mut OsEntropy).unwrap();
    purged(&home, owner.writer, 3);

    let late = crate::ingest_path(&home, &fork, &redactor(), &mut OsEntropy).unwrap();

    assert_eq!((late.refused, late.events, late.references), (3, 2, 0));
    assert_eq!(late.conflicts, 0, "no other content named the uuid");
    let store = Store::open(&home.store()).unwrap();
    assert_eq!(store.log(late.writer).unwrap().len(), 2);
    let again = crate::ingest_path(&home, &fork, &redactor(), &mut OsEntropy).unwrap();
    assert_eq!((again.refused, again.events), (0, 0));
}

#[test]
fn a_refusal_no_recorded_line_follows_still_moves_the_ingest_position() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = transcript(&dir, &numbered("p", 1, 3));
    let fork = dir.path().join("fork.jsonl");
    std::fs::write(&fork, numbered("f", 1, 3)).unwrap();
    let owner = crate::ingest_path(&home, &parent, &redactor(), &mut OsEntropy).unwrap();
    purged(&home, owner.writer, 3);

    let late = crate::ingest_path(&home, &fork, &redactor(), &mut OsEntropy).unwrap();
    let again = crate::ingest_path(&home, &fork, &redactor(), &mut OsEntropy).unwrap();
    std::fs::write(
        &fork,
        format!("{}{}", numbered("f", 1, 3), numbered("f", 7, 7)),
    )
    .unwrap();
    let grown = crate::ingest_path(&home, &fork, &redactor(), &mut OsEntropy).unwrap();

    assert_eq!((late.refused, late.events), (3, 0));
    assert_eq!((again.refused, again.events), (0, 0));
    assert_eq!((grown.refused, grown.events), (0, 1));
    assert_eq!(grown.generation, late.generation, "a growth, not a rewrite");
}

#[test]
fn a_refusal_between_recorded_lines_keeps_the_prefix_the_position_digests() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let parent = transcript(&dir, &numbered("p", 1, 3));
    let fork = dir.path().join("fork.jsonl");
    let mut text = numbered("f", 100, 100);
    text.push_str(&numbered("f", 2, 2));
    text.push_str(&numbered("f", 101, 101));
    std::fs::write(&fork, &text).unwrap();
    let owner = crate::ingest_path(&home, &parent, &redactor(), &mut OsEntropy).unwrap();
    purged(&home, owner.writer, 3);

    let late = crate::ingest_path(&home, &fork, &redactor(), &mut OsEntropy).unwrap();
    text.push_str(&numbered("f", 102, 102));
    std::fs::write(&fork, &text).unwrap();
    let grown = crate::ingest_path(&home, &fork, &redactor(), &mut OsEntropy).unwrap();

    assert_eq!((late.refused, late.events), (1, 2));
    assert_eq!(
        grown.generation, late.generation,
        "the prefix still matches"
    );
    assert_eq!((grown.refused, grown.events), (0, 1));
}

#[test]
fn a_purged_line_is_never_recorded_again_by_the_generation_an_unconfirmed_purge_starts() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = transcript(&dir, &numbered("p", 1, 3));
    let first = crate::ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();
    // The purge reads no transcript, so the source's prefix hash confirms
    // nothing and the next read starts a new generation of the source.
    purged(&home, first.writer, 1);

    let again = crate::ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();

    assert!(again.new_generation, "the hash confirms nothing");
    assert_eq!(again.refused, 1, "the purged line is refused, not recorded");
    assert_eq!(again.unchecked, 0, "every purged line keeps its uuid");
    assert_eq!(again.events, 2);
    let store = Store::open(&home.store()).unwrap();
    let recorded: Vec<String> = store
        .log(again.writer)
        .unwrap()
        .iter()
        .filter_map(|e| e.content.as_ref()?["text"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(recorded.len(), 4, "u2 and u3 of each generation");
    assert!(recorded.iter().all(|text| !text.contains("\"u1\"")));
}

#[test]
fn a_recorded_line_that_may_repeat_a_purged_line_kept_without_a_uuid_is_counted_unchecked() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    // A line with no uuid, one whose uuid redaction rewrites, one of the
    // first's length that keeps its uuid, and one with no uuid of
    // another length.
    let text = "{\"type\":\"summary\"}\n{\"uuid\":\"AKIAIOSFODNN7EXAMPLE\"}\n\
                {\"uuid\":\"u3aaaaa\"}\n{\"type\":\"another length\"}\n";
    let path = transcript(&dir, text);
    let first = crate::ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();
    assert_eq!(first.unchecked, 0, "nothing is purged yet");
    // The purge reads no transcript, so the next read starts a new
    // generation of the source, which reads every line again.
    purged(&home, first.writer, 2);

    let again = crate::ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();

    assert!(again.new_generation, "the hash confirms nothing");
    assert_eq!(again.refused, 0, "neither purged line keeps a uuid");
    assert_eq!(again.events, 4, "both are recorded again");
    assert_eq!(again.unchecked, 2, "and each is counted, no other line");
}

#[test]
fn a_refused_copy_is_passed_only_to_the_transaction_its_bytes_fall_in() {
    let dir = TempDir::new().unwrap();
    let home = home(&dir);
    let path = transcript(&dir, &numbered("p", 1, 3));
    let first = crate::ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();
    purged(&home, first.writer, 1);
    // More lines than one transaction takes follow the refused copy.
    let more = store::BATCH as u64 * 2 + 3;
    std::fs::write(&path, numbered("p", 1, more)).unwrap();

    let again = crate::ingest_path(&home, &path, &redactor(), &mut OsEntropy).unwrap();

    assert_eq!(again.refused, 1);
    assert_eq!(again.events as u64, more - 1);
}

#[test]
fn refused_copies_are_cut_to_the_offsets_a_transaction_covers() {
    let place = |offset| store::Place {
        line: offset + 1,
        offset,
        length: 1,
        uuid: None,
    };
    let refused = [place(0), place(10), place(20)];

    assert_eq!(super::refused_from(&refused, 0, 10), &refused[..1]);
    assert_eq!(super::refused_from(&refused, 10, 30), &refused[1..]);
    assert!(super::refused_from(&refused, 21, u64::MAX).is_empty());
}

#[test]
fn a_failed_recording_after_a_failed_append_is_said_beside_it() {
    let failed = |name: &str| crate::IngestError::Waits {
        name: name.to_owned(),
    };

    let ok: Result<u8, _> = super::settled(Ok(()), Ok(1));
    let append = super::settled(Err(failed("a")), Ok(1)).unwrap_err();
    let say = super::settled::<u8>(Ok(()), Err(failed("b"))).unwrap_err();
    let both = super::settled::<u8>(Err(failed("a")), Err(failed("b"))).unwrap_err();

    assert_eq!(ok.unwrap(), 1);
    assert_eq!(append.to_string(), failed("a").to_string());
    assert_eq!(say.to_string(), failed("b").to_string());
    assert_eq!(
        both.to_string(),
        format!(
            "{}; and what the recorded lines say was not recorded: {}",
            failed("a"),
            failed("b")
        )
    );
    assert!(std::error::Error::source(&both).is_some());
    assert!(!both.position_moved(), "a retry would read neither again");
}

/// The first address of the log of `writer(n)`.
fn first_of(n: u8) -> Address {
    Address::new(writer(n), record::id::Seq::FIRST)
}

/// A store in `dir` whose log of `writer(1)` holds a line, then a repeat
/// reference with each of `contents`; and the address of each.
fn repeats(dir: &TempDir, contents: &[Value]) -> (Store, Vec<Address>) {
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let event = |kind, content| NewEvent {
        kind,
        provenance: Provenance::HarnessText,
        content,
        commitment_key: CommitmentKey::from_bytes([7; 32]),
        transcript_timestamp: None,
    };
    let mut events = vec![event(EventKind::TranscriptLine, json!({"text": "a"}))];
    events.extend(
        contents
            .iter()
            .map(|c| event(EventKind::RepeatReference, c.clone())),
    );
    let at = store.append(writer(1), &events).unwrap();

    (store, at)
}

/// What the line a place names as the event of `kind` at `address` is
/// compared with.
fn compared(store: &Store, kind: EventKind, address: Address) -> Result<String, String> {
    let placed = Placed {
        place: store::Place {
            line: 1,
            offset: 0,
            length: 1,
            uuid: None,
        },
        address,
        kind,
    };

    text_of(store, &placed, usize::MAX)
        .map(|t| t.text)
        .map_err(|e| e.to_string())
}

#[test]
fn a_line_is_compared_with_what_its_event_or_the_one_it_repeats_holds() {
    let dir = TempDir::new().unwrap();
    let (mut store, at) = repeats(&dir, &[json!({"repeats": first_of(1).to_string()})]);
    let both = |store: &Store| {
        (
            compared(store, EventKind::TranscriptLine, at[0]).unwrap(),
            compared(store, EventKind::RepeatReference, at[1]).unwrap(),
        )
    };
    assert_eq!(both(&store), ("a".to_owned(), "a".to_owned()));

    // A purge of the line, then of its repeat reference too.
    for last in [1, 2] {
        let erase = store::Erase {
            writer: writer(1),
            first: record::id::Seq::FIRST,
            last: record::id::Seq::new(last).unwrap(),
        };
        store.purge(writer(3), &[], &[erase]).unwrap();

        assert_eq!(both(&store), (String::new(), String::new()), "{last}");
    }
}

#[test]
fn an_event_the_store_does_not_hold_or_that_names_none_is_an_error_not_an_empty_line() {
    let dir = TempDir::new().unwrap();
    let missing = first_of(2);
    let (store, at) = repeats(
        &dir,
        &[
            json!({"repeats": missing.to_string()}),
            json!({"repeats": "no address"}),
            json!({}),
        ],
    );

    for (kind, address, corrupt) in [
        (EventKind::TranscriptLine, missing, missing),
        (EventKind::RepeatReference, missing, missing),
        (EventKind::RepeatReference, at[1], missing),
        (EventKind::RepeatReference, at[2], at[2]),
        (EventKind::RepeatReference, at[3], at[3]),
    ] {
        let failed = compared(&store, kind, address).unwrap_err();

        let said = format!("the stored event {corrupt} is corrupt: ");
        assert!(failed.starts_with(&said), "{failed}");
    }
}

#[test]
fn a_source_that_cannot_be_read_again_is_an_error_not_a_rewrite() {
    let dir = TempDir::new().unwrap();
    let mut store = Store::open(&dir.path().join("store.db")).unwrap();
    let mut source = store.start_generation("t", "d").unwrap();
    source.position.offset = 10;

    let gone = behind(&source, 5, &dir.path().join("none"), &|| false);

    assert!(matches!(gone, Err(IngestError::Read { .. })), "{gone:?}");
    assert!(!behind(&source, 10, &dir.path().join("none"), &|| false).unwrap());
}

#[test]
fn an_append_and_a_recording_that_both_fail_are_both_said() {
    let failed =
        |what: &str| IngestError::Store(store::StoreError::Io(std::io::Error::other(what)));

    let both = settled::<()>(Err(failed("append")), Err(failed("record"))).unwrap_err();

    let said = both.to_string();
    assert!(said.contains("append") && said.contains("record"), "{said}");
    let cause = std::error::Error::source(&both).map(ToString::to_string);
    assert_eq!(cause, Some(failed("append").to_string()));
}
