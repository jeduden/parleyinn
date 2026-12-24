use std::path::PathBuf;

use super::*;
use crate::payload::PREVIEW_BYTES;
use crate::{NewEvent, SeatId, Store, StoredSeat};
use record::commitment::CommitmentKey;
use record::event::Provenance;
use serde_json::json;
use testkit::TempDir;

fn room(n: u8) -> RoomId {
    RoomId::derive(&[n; 32], &[2; 16])
}

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn open(dir: &TempDir) -> Store {
    Store::open(&dir.path().join("store.db")).unwrap()
}

fn seat(store: &mut Store, writer: WriterId, room: RoomId) {
    store
        .add_seat(&StoredSeat {
            writer,
            seat: SeatId::derive(&room, writer.digest().as_bytes()),
            room,
            certificate: json!({}),
        })
        .unwrap();
}

fn event(kind: EventKind, provenance: Provenance, content: Value) -> NewEvent {
    NewEvent {
        kind,
        provenance,
        content,
        commitment_key: CommitmentKey::from_bytes([9; 32]),
        transcript_timestamp: None,
    }
}

fn assign(writer: Option<WriterId>) -> NewEvent {
    let content = writer.map_or(json!({}), |w| json!({"writer": w.to_string()}));

    event(EventKind::WriterLabel, Provenance::Structural, content)
}

fn line(text: &str, provenance: Provenance) -> NewEvent {
    event(
        EventKind::TranscriptLine,
        provenance,
        json!({"line": 1, "text": text}),
    )
}

#[test]
fn a_label_is_the_rank_of_its_assignment() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    seat(&mut store, writer(9), room(1));
    store
        .append(
            writer(9),
            &[
                assign(Some(writer(1))),
                assign(Some(writer(2))),
                assign(Some(writer(1))),
                assign(None),
                assign(Some(writer(3))),
            ],
        )
        .unwrap();

    let labels = store.writer_labels(writer(9)).unwrap();

    let label = |n| Label::new(n).unwrap();
    assert_eq!(
        labels,
        BTreeMap::from([
            (writer(1), label(1)),
            (writer(2), label(2)),
            (writer(3), label(5)),
        ])
    );
    assert!(store.writer_labels(writer(8)).unwrap().is_empty());
}

#[test]
fn counts_cover_the_events_of_the_writers_or_the_rooms_reached() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    seat(&mut store, writer(1), room(1));
    seat(&mut store, writer(2), room(2));
    let boundary = json!({"type": "system", "subtype": "compact_boundary"}).to_string();
    let aside = json!({"type": "system", "subtype": "other"}).to_string();
    store
        .append(
            writer(1),
            &[
                line("a", Provenance::User),
                event(
                    EventKind::Recall,
                    Provenance::Assistant,
                    json!({"tool": "t"}),
                ),
                line(&boundary, Provenance::HarnessText),
                line(&aside, Provenance::HarnessText),
                line(&boundary, Provenance::Web),
                line("not json compact_boundary", Provenance::HarnessText),
                line("{\"compact_boundary\":1}", Provenance::HarnessText),
            ],
        )
        .unwrap();
    store
        .append(writer(2), &[line("b", Provenance::User)])
        .unwrap();

    let first = store.stats(&RecallReach::Writers(vec![writer(1)])).unwrap();
    let by_room = store.stats(&RecallReach::Rooms(vec![room(2)])).unwrap();
    let both = store
        .stats(&RecallReach::Rooms(vec![room(1), room(2)]))
        .unwrap();
    let none = store.stats(&RecallReach::Writers(vec![])).unwrap();

    assert_eq!(
        first,
        Stats {
            events: 7,
            recalls: 1,
            compactions: 1
        }
    );
    assert_eq!(
        by_room,
        Stats {
            events: 1,
            recalls: 0,
            compactions: 0
        }
    );
    assert_eq!(both.events, 8);
    assert_eq!(none, Stats::default());
}

#[test]
fn a_boundary_line_is_a_system_line_of_that_subtype_only() {
    let line = |l: &Value| json!({"line": 1, "text": l.to_string()}).to_string();

    assert!(is_compact_boundary(&line(
        &json!({"type": "system", "subtype": "compact_boundary"})
    )));
    assert!(!is_compact_boundary(&line(
        &json!({"type": "user", "subtype": "compact_boundary"})
    )));
    assert!(!is_compact_boundary("not json"));
    assert!(!is_compact_boundary(r#"{"line":1}"#));
    assert!(!is_compact_boundary(r#"{"text":"not json"}"#));
}

#[test]
fn certified_writers_come_in_the_order_the_device_seat_recorded_them() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    seat(&mut store, writer(9), room(1));
    let record = |w: Option<WriterId>| {
        let content = w.map_or(json!({}), |w| json!({"writer": w.to_string()}));
        event(
            EventKind::CertificateRecord,
            Provenance::Structural,
            content,
        )
    };
    store
        .append(
            writer(9),
            &[
                record(Some(writer(3))),
                record(None),
                record(Some(writer(1))),
                assign(Some(writer(2))),
            ],
        )
        .unwrap();

    assert_eq!(
        store.certified_writers(writer(9)).unwrap(),
        [writer(3), writer(1)]
    );
    assert!(store.certified_writers(writer(8)).unwrap().is_empty());
}

#[test]
fn the_head_of_a_log_is_its_last_seq_and_an_empty_log_has_none() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    seat(&mut store, writer(1), room(1));
    seat(&mut store, writer(2), room(1));
    store
        .append(
            writer(1),
            &[line("a", Provenance::User), line("b", Provenance::User)],
        )
        .unwrap();

    assert_eq!(store.head(writer(1)).unwrap(), Seq::new(2));
    assert_eq!(store.head(writer(2)).unwrap(), None);
    assert_eq!(store.head(writer(9)).unwrap(), None);
}

#[test]
fn the_contents_of_one_kind_come_in_seq_order_without_the_erased() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    seat(&mut store, writer(1), room(1));
    let act = |n: u64| {
        event(
            EventKind::PrincipalAct,
            Provenance::Operator,
            json!({"n": n}),
        )
    };
    store
        .append(
            writer(1),
            &[
                act(1),
                line("other kind", Provenance::Web),
                act(2),
                act(3),
                act(4),
            ],
        )
        .unwrap();
    store
        .conn
        .execute("UPDATE events SET content = NULL WHERE seq = 3", [])
        .unwrap();

    let found = store.contents(writer(1), EventKind::PrincipalAct).unwrap();

    let seqs: Vec<u64> = found.iter().map(|(s, _)| s.get()).collect();
    assert_eq!(seqs, [1, 4, 5]);
    assert_eq!(found[0].1, json!({"n": 1}));
    assert!(
        store
            .contents(writer(2), EventKind::PrincipalAct)
            .unwrap()
            .is_empty()
    );
}

/// REC-09: what derives from content in the payload store is what derives
/// from inline content.
#[test]
fn the_contents_of_one_kind_include_those_in_the_payload_store() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir).with_payload_threshold(100);
    seat(&mut store, writer(1), room(1));
    let act = |text: &str| {
        let content = json!({"act": text});
        event(EventKind::PrincipalAct, Provenance::Operator, content)
    };
    let long = "x".repeat(200);
    let added = store
        .append(writer(1), &[act("first"), act(&long), act("last")])
        .unwrap();
    assert!(store.event(added[1]).unwrap().unwrap().payload.is_some());

    let found = store.contents(writer(1), EventKind::PrincipalAct).unwrap();

    assert_eq!(
        found,
        [
            (added[0].seq, json!({"act": "first"})),
            (added[1].seq, json!({"act": long})),
            (added[2].seq, json!({"act": "last"})),
        ]
    );
}

/// A store holding one act whose content lies in the payload store, the
/// act's address and its payload file.
fn one_act_in_a_payload(dir: &TempDir) -> (Store, Address, PathBuf) {
    let mut store = open(dir).with_payload_threshold(100);
    seat(&mut store, writer(1), room(1));
    let content = json!({"act": "x".repeat(200)});
    let act = event(EventKind::PrincipalAct, Provenance::Operator, content);
    let at = store.append(writer(1), &[act]).unwrap()[0];
    let name = store.event(at).unwrap().unwrap().payload.unwrap().name;

    (store, at, dir.path().join("payloads").join(name))
}

/// Why the acts of `store`'s one writer cannot be read.
fn acts_unread(store: &Store) -> StoreError {
    store
        .contents(writer(1), EventKind::PrincipalAct)
        .unwrap_err()
}

/// I6: a quarantine in force may derive from an act that cannot be read
/// back, so its event is named and never left out.
#[test]
fn contents_that_do_not_parse_are_corruption_naming_their_event() {
    let dir = TempDir::new().unwrap();
    let (store, at, payload) = one_act_in_a_payload(&dir);

    std::fs::write(&payload, "not json").unwrap();
    let in_payload = acts_unread(&store);
    let inline = "UPDATE events SET payload = NULL, content = 'not json'";
    store.conn.execute(inline, []).unwrap();
    let inline = acts_unread(&store);

    for unread in [in_payload, inline] {
        assert!(
            matches!(&unread, StoreError::Corrupt { address: Some(a), .. } if *a == at),
            "{unread}"
        );
    }
}

#[test]
fn a_payload_that_is_gone_fails_the_contents_naming_its_event() {
    let dir = TempDir::new().unwrap();
    let (store, at, payload) = one_act_in_a_payload(&dir);
    std::fs::remove_file(&payload).unwrap();

    let unread = acts_unread(&store);

    assert!(
        matches!(&unread, StoreError::Payload { address, .. } if *address == at),
        "{unread}"
    );
}

/// REC-09: the row of an event whose content went to the payload store
/// holds that content whole too when its preview cuts none of it, so it
/// reads whatever is lost there. A longer one is left out, as is one with a
/// `text`, which is all its preview shows.
#[test]
fn the_contents_in_the_log_are_those_an_event_s_own_row_holds_whole() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    seat(&mut store, writer(1), room(1));
    let act = |content: &Value| {
        event(
            EventKind::PrincipalAct,
            Provenance::Operator,
            content.clone(),
        )
    };
    // The encoding of an act named by `letters` letters is 10 bytes longer.
    let named = |letters: usize| json!({"act": "x".repeat(letters)});
    let whole = [
        named(PREVIEW_BYTES),
        json!({"act": "é"}),
        named(PREVIEW_BYTES - 10),
    ];
    let left_out = [
        named(PREVIEW_BYTES - 9),
        json!({"act": "a pin's", "text": "short"}),
    ];
    let mut added = store.append(writer(1), &[act(&whole[0])]).unwrap();
    let mut store = store.with_payload_threshold(1);
    let other_kind = line("other kind", Provenance::Web);
    store.append(writer(1), &[other_kind]).unwrap();
    for content in left_out.iter().chain(&whole[1..]) {
        added.extend(store.append(writer(1), &[act(content)]).unwrap());
    }
    std::fs::remove_dir_all(dir.path().join("payloads")).unwrap();

    let found = store.contents_in_log(writer(1), EventKind::PrincipalAct);

    let seqs = [added[0].seq, added[3].seq, added[4].seq];
    let wanted: Vec<(Seq, Value)> = seqs.into_iter().zip(whole).collect();
    assert_eq!(found.unwrap(), wanted);
}

#[test]
fn a_seq_of_0_fails_the_contents_naming_its_writer() {
    let dir = TempDir::new().unwrap();
    let (store, ..) = one_act_in_a_payload(&dir);
    store.conn.execute("UPDATE events SET seq = 0", []).unwrap();

    let unread = acts_unread(&store);

    let said = format!("the store is corrupt: seq 0 of writer {}", writer(1));
    assert_eq!(unread.to_string(), said);
}

#[test]
fn a_range_shows_each_event_without_its_content_and_whether_it_was_erased() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    seat(&mut store, writer(1), room(1));
    store
        .append(
            writer(1),
            &[
                line("a", Provenance::Web),
                assign(None),
                line("c", Provenance::Web),
            ],
        )
        .unwrap();
    store
        .conn
        .execute(
            "UPDATE events SET content = NULL, commitment_key = NULL WHERE seq = 2",
            [],
        )
        .unwrap();

    let seq = |n: u64| Seq::new(n).unwrap();
    let found = store.range_events(writer(1), seq(2), seq(9)).unwrap();

    let shown: Vec<(u64, EventKind, Provenance, bool)> = found
        .iter()
        .map(|e| (e.seq.get(), e.kind, e.provenance.clone(), e.erased))
        .collect();
    assert_eq!(
        shown,
        [
            (2, EventKind::WriterLabel, Provenance::Structural, true),
            (3, EventKind::TranscriptLine, Provenance::Web, false)
        ]
    );
    let held = store.log(writer(1)).unwrap();
    assert_eq!(found[1].commitment, held[2].link.header.commitment);
    assert!(
        store
            .range_events(writer(2), seq(1), seq(9))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn an_event_shows_its_classes_timestamp_and_erasure() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    seat(&mut store, writer(1), room(1));
    let mut stamped = line("a", Provenance::Web);
    stamped.transcript_timestamp = Some("2026-01-01T00:00:00Z".to_owned());
    store.append(writer(1), &[stamped]).unwrap();
    let at = |n: u64| Address::new(writer(1), Seq::new(n).unwrap());

    let facts = store.event_facts(at(1)).unwrap().unwrap();

    assert_eq!(facts.kind, EventKind::TranscriptLine);
    assert_eq!(facts.provenance, Provenance::Web);
    assert_eq!(facts.timestamp.as_deref(), Some("2026-01-01T00:00:00Z"));
    assert!(!facts.erased);
    assert_eq!(store.event_facts(at(2)).unwrap(), None);
    store
        .conn
        .execute("UPDATE events SET kind = 'nonsense'", [])
        .unwrap();
    assert!(store.event_facts(at(1)).is_err());
}

#[test]
fn the_heads_a_device_seat_cited_come_in_the_order_it_cited_them() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    seat(&mut store, writer(1), room(1));
    seat(&mut store, writer(2), room(1));
    let seq = |n: u64| Seq::new(n).unwrap();
    store
        .append(writer(1), &[line("a", Provenance::Web)])
        .unwrap();
    store
        .append(writer(2), &[line("device", Provenance::Structural)])
        .unwrap();
    store
        .append(
            writer(1),
            &[line("b", Provenance::Web), line("c", Provenance::Web)],
        )
        .unwrap();
    store
        .append(writer(2), &[line("device again", Provenance::Structural)])
        .unwrap();
    store
        .append(writer(2), &[line("nothing new", Provenance::Structural)])
        .unwrap();

    let cited = store.citations(writer(2), writer(1)).unwrap();

    assert_eq!(cited, [(seq(1), seq(1)), (seq(2), seq(3))]);
    assert!(store.citations(writer(1), writer(2)).unwrap().len() <= 1);
    assert!(store.citations(writer(2), writer(9)).unwrap().is_empty());
}

#[test]
fn a_range_with_a_row_that_does_not_parse_is_corrupt() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    seat(&mut store, writer(1), room(1));
    store
        .append(writer(1), &[line("a", Provenance::Web)])
        .unwrap();
    let seq = Seq::new(1).unwrap();
    for (column, good, bad) in [
        ("kind", "transcript_line", "nonsense"),
        ("provenance", "web", "nonsense"),
    ] {
        let set = |value: &str| {
            store
                .conn
                .execute(&format!("UPDATE events SET {column} = '{value}'"), [])
                .unwrap()
        };
        set(bad);

        let err = store.range_events(writer(1), seq, seq).unwrap_err();

        assert!(err.to_string().contains(column), "{err}");
        set(good);
    }
    store
        .conn
        .execute("UPDATE events SET commitment = 'zz'", [])
        .unwrap();
    assert!(store.range_events(writer(1), seq, seq).is_err());
}
