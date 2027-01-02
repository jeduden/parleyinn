//! Visits of a writer's log: a page of it, or all of it, by the events a
//! reader keeps.

use super::*;

#[test]
fn a_reader_that_keeps_its_place_reads_only_what_follows_it() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(1), &new_events(3)).unwrap();
    let page = |after, kept| {
        let mut seqs = Vec::new();
        let mut take = |e: Stored| seqs.push(e.link.header.address.seq.get());
        let last = store.visit_page(writer(1), after, 2, &|_, _| kept, &mut take);
        (seqs, last.unwrap().map(Seq::get))
    };

    assert_eq!(page(0, true), (vec![1, 2], Some(2)));
    assert_eq!(page(2, true), (vec![3], Some(3)));
    assert_eq!(page(3, true), (vec![], None));
    assert_eq!(page(u64::MAX, true), (vec![], None));
    assert_eq!(page(0, false), (vec![], Some(2)), "passed, not read");
}

#[test]
fn a_visit_of_a_log_reads_only_the_events_it_keeps_in_seq_order() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir).with_payload_threshold(100);
    let kept = |n: u64| NewEvent {
        provenance: Provenance::ToolCall,
        ..sized_event(n as u8, 10)
    };
    store
        .append(writer(1), &[kept(1), sized_event(2, 900), kept(3)])
        .unwrap();
    // The skipped event's payload is gone: reading it would fail.
    std::fs::remove_dir_all(dir.path().join("payloads")).unwrap();

    let mut seen = Vec::new();
    store
        .visit_log(
            writer(1),
            &|kind, provenance| {
                kind == EventKind::TranscriptLine && *provenance == Provenance::ToolCall
            },
            &mut |event| seen.push((event.link.header.address.seq.get(), event.content)),
        )
        .unwrap();

    assert_eq!(
        seen,
        [
            (1, Some(json!({"line": 1, "text": "x".repeat(10)}))),
            (3, Some(json!({"line": 3, "text": "x".repeat(10)})))
        ]
    );
    let err = store
        .visit_log(writer(1), &|_, _| true, &mut |_| ())
        .unwrap_err();
    assert!(
        matches!(&err, StoreError::Payload { address, .. }
            if address.writer == writer(1) && address.seq.get() == 2),
        "{err}"
    );
}

#[test]
fn a_visit_of_a_log_reads_a_row_whose_class_does_not_parse_and_names_it_corrupt() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    store.append(writer(1), &new_events(2)).unwrap();
    store
        .conn
        .execute(
            "UPDATE events SET provenance = 'nonsense' WHERE seq = 2",
            [],
        )
        .unwrap();
    let mut seen = 0;

    let err = store
        .visit_log(writer(1), &|_, _| false, &mut |_| seen += 1)
        .unwrap_err();

    assert!(matches!(err, StoreError::Corrupt { .. }), "{err}");
    assert_eq!(seen, 0);
}

/// It tells what the whole event does, whether its content lies inline or
/// in a payload, and reads none of the heads it cites.
#[test]
fn an_event_s_kind_and_content_are_read_without_the_heads_it_cites() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir).with_payload_threshold(100);
    let long = NewEvent {
        content: json!({"text": "x".repeat(200)}),
        ..new_event(1)
    };
    store.append(writer(2), &[new_event(1)]).unwrap();
    store
        .append(writer(1), &[new_event(1), long, new_event(3)])
        .unwrap();
    store
        .purge(
            writer(2),
            &[],
            &[Erase {
                writer: writer(1),
                first: Seq::new(3).unwrap(),
                last: Seq::new(3).unwrap(),
            }],
        )
        .unwrap();
    let whole = store.log(writer(1)).unwrap();
    assert!(whole[1].payload.is_some() && whole[2].content.is_none());
    store
        .conn
        .execute("UPDATE event_heads SET other_hash = 'x'", [])
        .unwrap();

    for event in whole {
        let header = event.link.header;
        let read = store.kind_and_content(header.address).unwrap();
        assert_eq!(read, Some((header.kind, event.content)));
    }
    let past = Address::new(writer(1), Seq::new(9).unwrap());
    assert_eq!(store.kind_and_content(past).unwrap(), None);
}

#[test]
fn an_event_whose_kind_or_content_does_not_read_is_corrupt() {
    for (column, value) in [("kind", "x"), ("content", "{")] {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir);
        store.append(writer(1), &new_events(2)).unwrap();
        set(&store, column, value);
        let at = Address::new(writer(1), Seq::new(2).unwrap());

        let err = store.kind_and_content(at).unwrap_err();

        assert!(
            matches!(&err, StoreError::Corrupt { address: Some(a), what } if *a == at && what.starts_with(column)),
            "{err}"
        );
    }
}
