use std::io::Cursor;

use super::*;
use crate::search_index::INDEXING_CAP;
use crate::{Place, Position};

/// The text of a transcript line streamed into the payload store
/// (SEC-05): longer than the search index's cap, with characters that a
/// read splits and that its encoding escapes.
fn streamed() -> String {
    format!("needle \"\\\n\u{1}{}tail", "é😀 ".repeat(150_000))
}

/// A copy of a writer whose one event was streamed from `text`, never
/// held whole.
fn copy_of_a_long_line(dir: &TempDir, text: &str) -> Store {
    let mut source = open(dir, "source");
    source.add_seat(&seat(writer(1), 1)).unwrap();
    let id = source.start_generation("t", "d").unwrap().id;
    let place = Place {
        line: 1,
        offset: 0,
        length: text.len() as u64,
        uuid: None,
    };
    let position = Position {
        offset: place.length,
        lines: 1,
        ..Position::start()
    };
    let head = &text[..text.ceil_char_boundary(INDEXING_CAP)];
    assert!(head.len() < text.len());
    source
        .append_long_line(
            writer(1),
            &line(head, 1),
            &mut Cursor::new(text.as_bytes()),
            &place,
            true,
            id,
            &position,
            crate::Along::default(),
        )
        .unwrap();

    copy_of(dir, &source, "copy")
}

/// ADM-06, SEC-05: a line too long to hold was streamed into the payload
/// store when it was ingested, and comes back as any event does.
#[test]
fn a_streamed_line_is_reinstated_whole() {
    let dir = TempDir::new().unwrap();
    let text = streamed();
    let copy = copy_of_a_long_line(&dir, &text);
    let mut home = home(&dir);

    home.reinstate(
        &copy,
        &all_of(&copy, &[writer(1)]),
        device(),
        &[],
        &[],
        fine,
    )
    .unwrap();

    let held = home.log(writer(1)).unwrap();
    assert_eq!(held, copy.log(writer(1)).unwrap());
    assert_eq!(held[0].content, Some(line(&text, 1).content));
    for table in ["events", "segments"] {
        assert_eq!(
            rows_of(&home, table, writer(1)),
            rows_of(&copy, table, writer(1))
        );
    }
    assert_eq!(payload_files(&home).len(), 1);
    assert_eq!(payload_files(&home), payload_files(&copy));
    assert!(home.search_index_is_derived(&|| true).unwrap());
}

/// ADM-07: a purge erases it like any other, and a copy taken after the
/// purge brings back nothing of it.
#[test]
fn a_streamed_line_is_purged_once_reinstated_and_stays_purged_in_a_copy() {
    let dir = TempDir::new().unwrap();
    let copy = copy_of_a_long_line(&dir, &streamed());
    let taken = all_of(&copy, &[writer(1)]);
    let mut held = home(&dir);
    held.reinstate(&copy, &taken, device(), &[], &[], fine)
        .unwrap();
    let line = Erase {
        writer: writer(1),
        first: seq(1),
        last: seq(1),
    };

    held.purge(device(), &[recorded(92)], &[line]).unwrap();

    let purged = copy_of(&dir, &held, "purged");
    let mut third = open(&dir, "third");
    third.add_seat(&seat(writer(8), 8)).unwrap();
    third
        .reinstate(&purged, &taken, writer(8), &[], &[], fine)
        .unwrap();
    for store in [&held, &third] {
        let event = store.event(Address::new(writer(1), seq(1))).unwrap();
        let event = event.unwrap();
        assert_eq!(event.link, copy.log(writer(1)).unwrap()[0].link);
        assert_eq!((event.content, event.payload), (None, None));
        assert!(event.commitment_key.is_none(), "its hash is keyed by it");
        assert_eq!(payload_files(store), []);
        assert!(store.search_index_is_derived(&|| true).unwrap());
    }
}
