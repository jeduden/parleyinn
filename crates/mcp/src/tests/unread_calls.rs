//! A recall tool that cannot read what it needs (RCL-04, OPS-01, I6):
//! its answer names the search index, the quarantine set or the record
//! in fixed text, and the call leaves one note of it, which alone holds
//! the cause. A search that leaves out an event it cannot place is
//! served, and leaves one note that its hits may fall short.

use super::erasure_calls::{purge, quarantine, quarantine_what};
use super::recall_calls::*;
use super::*;
use administration::act::{self, Act, Class};
use administration::quarantine::{Quarantine, Selector};
use record::id::{Address, Seq};

/// The notes the last call left, but the one of its scope.
fn notes_of(server: &Server) -> Vec<Note> {
    let mut notes = server.take_notes();
    notes.retain(|n| !matches!(n, Note::Extended { .. }));

    notes
}

/// What the failed call of `name` that said `said` could not read: it
/// left one note of it, whose cause the answer does not hold.
pub(crate) fn unread_by(server: &Server, name: &str, said: &str) -> Unread {
    let notes = notes_of(server);
    let [Note::Unread { tool, what, cause }] = notes.as_slice() else {
        panic!("{name} said {said:?} and left {notes:?}");
    };
    assert_eq!(*tool, name);
    assert_eq!(said, what.refusal());
    assert!(
        !cause.is_empty() && !said.contains(cause.as_str()),
        "{cause}"
    );

    *what
}

/// What a call of `name` in the personal room could not read.
fn unread_in_room(server: &mut Server, name: &str, mut arguments: Value) -> Unread {
    arguments["scope"] = json!("room");
    let said = refusal(&tool(server, name, arguments));

    unread_by(server, name, &said)
}

/// What recalling the pins at `seqs` of the fixture's run could not
/// read, as `parinn pin list` recalls them.
fn unread_pins(server: &mut Server, f: &Fixture, seqs: &[u64]) -> Unread {
    let seqs: Vec<Seq> = seqs.iter().map(|n| Seq::new(*n).unwrap()).collect();
    let said = server.recall_pins(f.ingested.writer, &seqs, None);

    unread_by(server, "pin_list", &said.unwrap_err())
}

/// Makes the event at `seq` of `writer` one no parinn can parse.
fn spoil(f: &Fixture, writer: WriterId, seq: u64) {
    f.sql(&format!(
        "UPDATE events SET kind = 'not_a_kind' WHERE seq = {seq} AND writer = '{writer}'"
    ));
}

/// Makes the seat of the fixture's run one that does not parse.
fn spoil_seat(f: &Fixture) {
    f.sql(&format!(
        "UPDATE seats SET room = 'no room' WHERE writer = '{}'",
        f.ingested.writer
    ));
}

/// The address of the event at `seq` of the fixture's run.
fn at(f: &Fixture, seq: u64) -> String {
    format!("{}:{seq}", f.ingested.writer)
}

#[test]
fn a_key_set_that_cannot_be_read_is_the_record_not_the_index_nor_one_address() {
    let f = fixture_of(&lines(2, 5));
    let mut server = f.server();
    spoil(&f, device(&f), 1);

    let search = unread_in_room(&mut server, "event_search", json!({"query": "line"}));
    let expand = unread_in_room(&mut server, "event_expand", json!({"range": at(&f, 1)}));
    let get = unread_in_room(&mut server, "event_get", json!({"address": at(&f, 1)}));
    let pins = unread_pins(&mut server, &f, &[1]);

    assert_eq!([search, expand, get, pins], [Unread::Record; 4]);
}

#[test]
fn a_quarantine_set_that_cannot_be_read_is_named_as_what_it_is() {
    let f = fixture_of(&lines(2, 5));
    quarantine_what(&f, Selector::run("another-run").unwrap());
    let mut server = f.server();
    // One that names a run is read against the run each writer records.
    f.sql("ALTER TABLE ingested_runs RENAME TO moved");

    let search = unread_in_room(&mut server, "event_search", json!({"query": "line"}));
    let expand = unread_in_room(&mut server, "event_expand", json!({"range": at(&f, 2)}));
    let get = unread_in_room(&mut server, "event_get", json!({"address": at(&f, 2)}));
    let pins = unread_pins(&mut server, &f, &[2]);

    assert_eq!([search, expand, get, pins], [Unread::QuarantineSet; 4]);
}

/// Records a widening quarantine of the fixture and damages its selector:
/// the address of its act.
fn unread_widening(f: &Fixture) -> Address {
    let mut store = Store::open(&f.home.store()).unwrap();
    let node = Node::find(&f.home, &store).unwrap();
    let add = Act::QuarantineAdd {
        selector: Selector::run("another-run").unwrap(),
        reason: "suspect".to_owned(),
        class: Class::Widening,
        seen: Vec::new(),
    };
    let act = act::record(&mut store, &node, &add, &[], &mut OsEntropy).unwrap();
    f.sql(
        "UPDATE events SET content = json_set(content, '$.selector', 'x') \
         WHERE json_valid(content) AND json_extract(content, '$.act') = 'quarantine_add'",
    );

    act
}

/// SEC-12, I5: no one can tell what it covers, so no recall tool answers
/// until a release names its act.
#[test]
fn a_widening_quarantine_whose_selector_does_not_read_refuses_every_recall_tool() {
    let f = fixture_of(&lines(2, 5));
    let act = unread_widening(&f);
    let mut server = f.server();
    let calls = [
        ("event_search", json!({"query": "line"})),
        ("event_expand", json!({"range": at(&f, 1)})),
        ("event_get", json!({"address": at(&f, 1)})),
        ("landmark_list", json!({})),
        ("pin_list", json!({})),
        ("stat_list", json!({})),
    ];

    for (name, arguments) in &calls {
        let unread = unread_in_room(&mut server, name, arguments.clone());
        assert_eq!(unread, Unread::WideningQuarantine(act), "{name}");
    }
    let pins = unread_pins(&mut server, &f, &[1]);
    assert_eq!(pins, Unread::WideningQuarantine(act));

    let mut store = Store::open(&f.home.store()).unwrap();
    let node = Node::find(&f.home, &store).unwrap();
    let selector = Selector::Range {
        writer: act.writer,
        first: act.seq,
        last: act.seq,
    };
    let release = Act::QuarantineRelease { selector };
    act::record(&mut store, &node, &release, &[], &mut OsEntropy).unwrap();
    for (name, mut arguments) in calls {
        arguments["scope"] = json!("room");
        let answered = tool(&mut server, name, arguments);
        assert_eq!(answered["isError"], false, "{name}: {answered}");
    }
}

#[test]
fn an_event_that_cannot_be_read_is_the_record_at_the_address_asked_for() {
    let f = fixture_of(&lines(3, 5));
    let mut server = f.server();
    spoil(&f, f.ingested.writer, 2);

    let itself = unread_in_room(&mut server, "event_get", json!({"address": at(&f, 2)}));
    let ranged = unread_in_room(
        &mut server,
        "event_expand",
        json!({"range": format!("{}-3", at(&f, 1))}),
    );
    // An event is served only once its predecessor's hash checks.
    let after = unread_in_room(&mut server, "event_get", json!({"address": at(&f, 3)}));
    spoil_seat(&f);
    let seat = unread_in_room(&mut server, "event_get", json!({"address": at(&f, 1)}));

    assert_eq!([itself, ranged, after, seat], [Unread::RecordAtAddress; 4]);
}

#[test]
fn a_tombstone_whose_reason_is_not_known_is_the_record_at_its_address() {
    let f = fixture_of(&lines(3, 5));
    purge(&f, 2, 2);
    let mut server = f.server();
    f.sql(
        "UPDATE events SET content = replace(content, '\"purged\"', '\"unheard_of\"') \
         WHERE kind = 'tombstone'",
    );

    let what = unread_in_room(&mut server, "event_get", json!({"address": at(&f, 2)}));

    assert_eq!(what, Unread::RecordAtAddress);
}

/// The label an item shows is read for a call that names its writer by
/// id too (RCL-08). That it cannot be is noted once, as what it is.
#[test]
fn labels_that_cannot_be_read_are_the_labels_failure_and_no_other_note() {
    let f = fixture_of(&lines(2, 5));
    let mut server = f.server().with_labeller(device(&f));
    f.sql("ALTER TABLE events RENAME TO moved");
    let arguments = json!({"address": at(&f, 1), "scope": "room"});

    let got = refusal(&tool(&mut server, "event_get", arguments));
    let by_address = ("event_get", got, notes_of(&server));
    let listed = server.recall_pins(f.ingested.writer, &[Seq::FIRST], None);
    let by_seq = ("pin_list", listed.unwrap_err(), notes_of(&server));

    for (name, said, notes) in [by_address, by_seq] {
        assert_eq!(said, NO_LABELS, "{name}");
        let [Note::LabelsFailed { tool, cause }] = notes.as_slice() else {
            panic!("{name}: {notes:?}");
        };
        assert_eq!(*tool, name);
        assert!(cause.contains("no such table"), "{cause}");
    }
}

/// The seat a hit's writer has is read again for its item: the key set
/// read every seat before.
#[test]
fn a_seat_lost_after_the_key_set_was_read_is_the_record() {
    let f = fixture_of(&lines(1, 5));
    let server = f.server();
    let keys = KeySet::load(&server.store, &server.node.device_key).unwrap();
    let mut seats = BTreeMap::new();
    spoil_seat(&f);

    let refused = server.seated(&keys, f.ingested.writer, &mut seats);
    let said = server.answer("event_search", refused.unwrap_err());

    assert_eq!(unread_by(&server, "event_search", &said), Unread::Record);
}

/// A search returns no hit whose event the record lacks, as its query
/// joins the two. Were an event gone when its hit is read, that would be a
/// failed read, to be noted, and no address the caller got wrong.
#[test]
fn a_hit_whose_event_the_record_lacks_is_a_failed_read_that_names_it() {
    let f = fixture_of(&lines(2, 5));
    let server = f.server();
    let keys = KeySet::load(&server.store, &server.node.device_key).unwrap();
    let quarantine = Quarantine::load(&server.store, server.node.personal_room).unwrap();
    let room = json!({"scope": "room"});
    let scope = server.scope_of(&room, None, "event_search").unwrap();
    let mut seats = BTreeMap::new();
    let address = Address::new(f.ingested.writer, Seq::new(2).unwrap());
    f.sql(&format!(
        "DELETE FROM events WHERE seq = 2 AND writer = '{}'",
        address.writer
    ));

    let hit = store::Hit {
        address,
        score: 1.0,
    };
    let shown = server.hit_item(&hit, &keys, &scope, &mut seats);
    let untrusted = Some(Level::Untrusted);
    let filtered = server.may_return(address, untrusted, &keys, &quarantine, &mut seats);

    for refused in [shown.unwrap_err(), filtered.unwrap_err()] {
        let cause = format!("the search index names {address}, where the record has no event");
        let what = Unread::Record;
        assert_eq!(refused, Refusal::Unread { what, cause });
    }
}

/// The addresses a served search returned, and the notes it left but the
/// one of its scope.
fn searched(server: &mut Server, mut arguments: Value) -> (Vec<String>, Vec<Note>) {
    arguments["scope"] = json!("room");
    let envelope = envelope_of(&tool(server, "event_search", arguments));

    (contents(&envelope), notes_of(server))
}

#[test]
fn a_search_notes_once_that_it_left_out_events_whose_trust_cannot_be_read() {
    let f = fixture_of(&lines(4, 5));
    let mut server = f.server();
    spoil(&f, f.ingested.writer, 1);
    spoil(&f, f.ingested.writer, 3);
    let arguments = json!({"query": "line", "trust": "untrusted"});

    let (mut returned, notes) = searched(&mut server, arguments);

    returned.sort();
    assert_eq!(returned, ["line 2 wwwww", "line 4 wwwww"]);
    let [Note::HitLeftOut { tool, cause }] = notes.as_slice() else {
        panic!("{notes:?}");
    };
    assert_eq!(*tool, "event_search");
    assert!(cause.contains("is corrupt: kind"), "{cause}");
}

#[test]
fn a_search_notes_once_that_it_left_out_events_whose_quarantine_cannot_be_read() {
    let f = fixture_of(&lines(4, 5));
    // While a selector is in force, each event's row is read to ask
    // whether it holds the event.
    quarantine_what(&f, Selector::run("another-run").unwrap());
    let mut server = f.server();
    spoil(&f, f.ingested.writer, 1);
    spoil(&f, f.ingested.writer, 3);

    let (mut returned, notes) = searched(&mut server, json!({"query": "line"}));

    returned.sort();
    assert_eq!(returned, ["line 2 wwwww", "line 4 wwwww"]);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(matches!(notes[0], Note::HitLeftOut { .. }), "{notes:?}");
}

#[test]
fn a_search_that_leaves_out_what_it_read_notes_nothing() {
    let f = fixture_of(&lines(3, 5));
    quarantine(&f, 2, 2);
    let mut server = f.server();

    let quarantined = searched(&mut server, json!({"query": "line"}));
    let trusted = searched(&mut server, json!({"query": "line", "trust": "trusted"}));

    assert_eq!(quarantined.0.len(), 2);
    assert_eq!(quarantined.1, []);
    assert_eq!(trusted, (Vec::new(), Vec::new()));
}

/// A call that fails is noted as failed, not also as short.
#[test]
fn a_search_that_left_an_event_out_and_then_fails_leaves_the_one_note() {
    let f = fixture_of(&lines(3, 5));
    let mut server = f.server();
    let writer = f.ingested.writer;
    spoil(&f, writer, 1);
    f.sql(&format!(
        "UPDATE events SET content = 'not json' WHERE seq = 2 AND writer = '{writer}'"
    ));
    let arguments = json!({"query": "line", "trust": "untrusted"});

    let what = unread_in_room(&mut server, "event_search", arguments);

    assert_eq!(what, Unread::Record);
}
