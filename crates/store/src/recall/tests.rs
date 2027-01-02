use super::*;
use crate::payload::PREVIEW_BYTES;
use crate::{NewEvent, SeatId, Store, StoredSeat};
use record::commitment::CommitmentKey;
use record::digest::Digest;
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

/// A new event under a commitment key of its content's own, as a payload
/// is named by that key.
fn event(kind: EventKind, provenance: Provenance, content: Value) -> NewEvent {
    let key = Digest::of(&[content.to_string().as_bytes()]);

    NewEvent {
        kind,
        provenance,
        content,
        commitment_key: CommitmentKey::from_bytes(*key.as_bytes()),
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

/// The payload thresholds that hold every content inline and every
/// content in the payload store: what is derived is the same (REC-09).
const THRESHOLDS: [usize; 2] = [crate::DEFAULT_PAYLOAD_THRESHOLD, 1];

#[test]
fn a_label_is_the_rank_of_its_assignment() {
    for threshold in THRESHOLDS {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir).with_payload_threshold(threshold);
        seat(&mut store, writer(9), room(1));
        store
            .append(
                writer(9),
                &[
                    assign(Some(writer(1))),
                    assign(Some(writer(2))),
                    assign(Some(writer(1))),
                    assign(None),
                    assign(Some(writer(4))),
                    assign(Some(writer(3))),
                ],
            )
            .unwrap();
        let erase = "UPDATE events SET content = NULL, payload = NULL WHERE seq = 5";
        store.conn.execute(erase, []).unwrap();

        let labels = store.writer_labels(writer(9)).unwrap();

        let label = |n| Label::new(n).unwrap();
        assert_eq!(
            labels,
            BTreeMap::from([
                (writer(1), label(1)),
                (writer(2), label(2)),
                (writer(3), label(6)),
            ]),
            "threshold {threshold}"
        );
        assert!(store.writer_labels(writer(8)).unwrap().is_empty());
    }
}

#[test]
fn counts_cover_the_events_of_the_writers_or_the_rooms_reached() {
    for threshold in THRESHOLDS {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir).with_payload_threshold(threshold);
        seat(&mut store, writer(1), room(1));
        seat(&mut store, writer(2), room(2));
        let boundary = json!({"type": "system", "subtype": "compact_boundary"}).to_string();
        let escaped = boundary.replace("boundary", "bound\\u0061ry");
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
                    line(&escaped, Provenance::HarnessText),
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
                events: 8,
                recalls: 1,
                compactions: 2
            },
            "threshold {threshold}"
        );
        assert_eq!(
            by_room,
            Stats {
                events: 1,
                recalls: 0,
                compactions: 0
            }
        );
        assert_eq!(both.events, 9);
        assert_eq!(none, Stats::default());
    }
}

#[test]
fn a_boundary_line_is_a_system_line_of_that_subtype_only() {
    let line = |l: &Value| json!({"line": 1, "text": l.to_string()});

    assert!(is_compact_boundary(&line(
        &json!({"type": "system", "subtype": "compact_boundary"})
    )));
    assert!(!is_compact_boundary(&line(
        &json!({"type": "user", "subtype": "compact_boundary"})
    )));
    assert!(!is_compact_boundary(&json!({"line": 1})));
    assert!(!is_compact_boundary(&json!({"text": "not json"})));
}

#[test]
fn a_content_names_a_writer_by_its_id_only() {
    let named = |writer: Value| writer_in(&json!({"writer": writer}));

    assert_eq!(named(json!(writer(1).to_string())), Some(writer(1)));
    assert_eq!(named(json!("not a writer")), None);
    assert_eq!(named(json!(1)), None);
    assert_eq!(writer_in(&json!({})), None);
}

#[test]
fn certified_writers_come_in_the_order_the_device_seat_recorded_them() {
    let record = |w: Option<WriterId>| {
        let content = w.map_or(json!({}), |w| json!({"writer": w.to_string()}));
        event(
            EventKind::CertificateRecord,
            Provenance::Structural,
            content,
        )
    };
    for threshold in THRESHOLDS {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir).with_payload_threshold(threshold);
        seat(&mut store, writer(9), room(1));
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
            [writer(3), writer(1)],
            "threshold {threshold}"
        );
        assert!(store.certified_writers(writer(8)).unwrap().is_empty());
    }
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
    let with_erased: Vec<(u64, bool)> = store
        .contents_and_erased(writer(1), EventKind::PrincipalAct)
        .unwrap()
        .iter()
        .map(|(s, content)| (s.get(), content.is_some()))
        .collect();
    assert_eq!(with_erased, [(1, true), (3, false), (4, true), (5, true)]);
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

/// A store whose one writer holds, in the payload store, an event of each
/// kind whose content is derived from here, and their addresses.
fn one_of_each(dir: &TempDir) -> (Store, Vec<Address>) {
    let mut store = open(dir).with_payload_threshold(1);
    seat(&mut store, writer(1), room(1));
    let certificate = json!({"writer": writer(3).to_string()});
    let act = json!({"act": "quarantine"});
    let boundary = json!({"type": "system", "subtype": "compact_boundary"}).to_string();
    let events = [
        assign(Some(writer(2))),
        event(
            EventKind::CertificateRecord,
            Provenance::Structural,
            certificate,
        ),
        event(EventKind::PrincipalAct, Provenance::Operator, act),
        line(&boundary, Provenance::HarnessText),
    ];
    let at = store.append(writer(1), &events).unwrap();

    (store, at)
}

/// Why what is derived from each event of [`one_of_each`] cannot be, in
/// their order.
fn unread(store: &Store) -> [StoreError; 4] {
    let writers = RecallReach::Writers(vec![writer(1)]);

    [
        store.writer_labels(writer(1)).unwrap_err(),
        store.certified_writers(writer(1)).unwrap_err(),
        store
            .contents(writer(1), EventKind::PrincipalAct)
            .unwrap_err(),
        store.stats(&writers).unwrap_err(),
    ]
}

/// I6: what derives from a content that cannot be read back, as a
/// quarantine in force may, names its event and never leaves it out.
#[test]
fn contents_that_do_not_parse_are_corruption_naming_their_event() {
    let dir = TempDir::new().unwrap();
    let (store, at) = one_of_each(&dir);

    for payload in std::fs::read_dir(dir.path().join("payloads")).unwrap() {
        std::fs::write(payload.unwrap().path(), "not json").unwrap();
    }
    let in_payload = unread(&store);
    let inline = "UPDATE events SET payload = NULL, content = 'not json compact_boundary'";
    store.conn.execute(inline, []).unwrap();
    let inline = unread(&store);

    for (unread, at) in in_payload.iter().zip(&at).chain(inline.iter().zip(&at)) {
        assert!(
            matches!(unread, StoreError::Corrupt { address: Some(a), .. } if a == at),
            "{unread}"
        );
    }
}

#[test]
fn a_payload_that_is_gone_fails_what_derives_from_it_naming_its_event() {
    let dir = TempDir::new().unwrap();
    let (store, at) = one_of_each(&dir);
    std::fs::remove_dir_all(dir.path().join("payloads")).unwrap();

    for (unread, at) in unread(&store).iter().zip(&at) {
        assert!(
            matches!(unread, StoreError::Payload { address, .. } if address == at),
            "{unread}"
        );
    }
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
    let wanted: Vec<_> = seqs.into_iter().zip(whole.map(Some)).collect();
    assert_eq!(found.unwrap(), wanted);
}

#[test]
fn a_seq_below_1_fails_what_derives_from_its_event_naming_its_writer() {
    let dir = TempDir::new().unwrap();
    let (store, _) = one_of_each(&dir);
    let below_1 = "UPDATE events SET seq = 1 - seq";
    store.conn.execute(below_1, []).unwrap();

    let said = unread(&store).map(|unread| unread.to_string());

    let w = writer(1);
    assert_eq!(
        said,
        [
            format!("the store is corrupt: seq 0 of writer {w}"),
            format!("the store is corrupt: seq -1 of writer {w}"),
            format!("the store is corrupt: seq -2 of writer {w}"),
            format!("the store is corrupt: place of writer \"{w}\" seq -3"),
        ]
    );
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
    let one = |n| AddressRange::one(at(n));
    let erased = |s: &Store| s.erased_among(&[one(1), one(2)].into()).unwrap();
    assert!(erased(&store).is_empty());
    assert_eq!(store.event_facts(at(2)).unwrap(), None);
    let erase = "UPDATE events SET content = NULL, commitment_key = NULL";
    store.conn.execute(erase, []).unwrap();
    assert_eq!(
        erased(&store),
        [(one(1), 1)].into(),
        "the other is not there"
    );
    assert!(store.erased_among(&[].into()).unwrap().is_empty());
    store
        .conn
        .execute("UPDATE events SET kind = 'nonsense'", [])
        .unwrap();
    assert!(store.event_facts(at(1)).is_err());
    let renamed = "ALTER TABLE events RENAME COLUMN payload TO other";
    store.conn.execute(renamed, []).unwrap();
    assert!(store.erased_among(&[one(1)].into()).is_err());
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

#[test]
fn the_hashes_of_a_writer_come_in_seq_order_with_no_content_read() {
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
    let held = store.log(writer(1)).unwrap();
    // The second event is erased, and the third's content does not read.
    store
        .conn
        .execute_batch(
            "UPDATE events SET content = NULL, commitment_key = NULL WHERE seq = 2;
             UPDATE events SET content = 'not json' WHERE seq = 3",
        )
        .unwrap();

    let found = store.hashes(writer(1)).unwrap();

    let want = |n: usize, kind, erased| HeldHash {
        seq: Seq::new(n as u64).unwrap(),
        hash: held[n - 1].link.hash,
        kind,
        erased,
    };
    assert_eq!(
        found,
        [
            want(1, EventKind::TranscriptLine, false),
            want(2, EventKind::WriterLabel, true),
            want(3, EventKind::TranscriptLine, false),
        ]
    );
    assert!(store.hashes(writer(2)).unwrap().is_empty());
}

#[test]
fn a_hash_whose_row_does_not_parse_names_its_event_and_what() {
    let at = Address::new(writer(1), Seq::FIRST);
    for (column, value, says) in [
        ("seq", "-1", format!("seq -1 of writer {}", writer(1))),
        ("kind", "'nonsense'", format!("the stored event {at}")),
        (
            "hash",
            "'x'",
            format!("the stored event {at} holds a digest"),
        ),
    ] {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir);
        seat(&mut store, writer(1), room(1));
        store
            .append(writer(1), &[line("a", Provenance::Web)])
            .unwrap();
        store
            .conn
            .execute(&format!("UPDATE events SET {column} = {value}"), [])
            .unwrap();

        let err = store.hashes(writer(1)).unwrap_err();

        assert!(err.to_string().contains(&says), "{column}: {err}");
        assert_eq!(
            matches!(err, StoreError::Digest { .. }),
            column == "hash",
            "{err}"
        );
    }
}

#[test]
fn the_heads_a_range_cites_come_with_the_event_that_cites_each() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    for n in [1, 2, 3] {
        seat(&mut store, writer(n), room(1));
    }
    // Writer 1 cites both others, then writer 2 again.
    for n in [2, 3, 1, 1, 2, 1] {
        let event = line("text", Provenance::Web);
        store.append(writer(n), &[event]).unwrap();
    }
    let newest = |n: u8, seq: u64| {
        let at = Address::new(writer(n), Seq::new(seq).unwrap());
        SeenHead::new(at, store.event(at).unwrap().unwrap().link.hash)
    };
    let [one, two, three] = [1, 2, 3].map(|n| Seq::new(n).unwrap());

    let all = store.cited_heads(writer(1), one, three).unwrap();
    let later = store.cited_heads(writer(1), two, three).unwrap();

    let mut first = [(one, newest(2, 1)), (one, newest(3, 1))];
    first.sort_by_key(|(_, head)| head.address.writer.to_string());
    assert_eq!(all[..2], first);
    assert_eq!(all[2..], [(three, newest(2, 2))]);
    assert_eq!(later, all[2..]);
}

#[test]
fn a_cited_head_that_does_not_parse_names_the_event_citing_it() {
    let at = Address::new(writer(1), Seq::FIRST);
    for (column, value, says) in [
        (
            "other_writer",
            "'x'",
            format!("{at} is corrupt: cited head"),
        ),
        ("other_seq", "0", format!("{at} is corrupt: cited head seq")),
        ("other_hash", "'x'", format!("{at} holds a digest")),
    ] {
        let dir = TempDir::new().unwrap();
        let mut store = open(&dir);
        for n in [2, 1] {
            seat(&mut store, writer(n), room(1));
            let event = line("text", Provenance::Web);
            store.append(writer(n), &[event]).unwrap();
        }
        store
            .conn
            .execute(&format!("UPDATE event_heads SET {column} = {value}"), [])
            .unwrap();

        let err = store
            .cited_heads(writer(1), Seq::FIRST, Seq::FIRST)
            .unwrap_err();

        assert!(err.to_string().contains(&says), "{column}: {err}");
    }
}

/// SEC-31: a landmark names a range, and a line may name many of one log.
#[test]
fn the_erased_events_of_each_range_are_counted_and_listed() {
    let dir = TempDir::new().unwrap();
    let mut store = open(&dir);
    for n in [1, 2] {
        seat(&mut store, writer(n), room(1));
        let lines: Vec<_> = ["a", "b", "c", "d", "e", "f"]
            .map(|text| line(text, Provenance::Web))
            .into();
        store.append(writer(n), &lines).unwrap();
    }
    let erase = "UPDATE events SET content = NULL, commitment_key = NULL WHERE seq IN (2, 3, 6)";
    store.conn.execute(erase, []).unwrap();
    let seq = |n: u64| Seq::new(n).unwrap();
    let range = |w, first, last| AddressRange {
        first: Address::new(writer(w), seq(first)),
        last: seq(last),
    };
    // The second outlasts each later one of its log.
    let wide = [
        range(1, 1, 2),
        range(1, 1, 6),
        range(1, 2, 5),
        range(1, 4, 5),
        range(2, 3, 9),
    ];
    let named = wide.into_iter().chain([range(1, 6, 6), range(1, 1, 1)]);

    let counted = store.erased_among(&named.collect()).unwrap();

    let want = [
        (range(1, 1, 2), 1),
        (range(1, 1, 6), 3),
        (range(1, 2, 5), 2),
        (range(1, 6, 6), 1),
        (range(2, 3, 9), 2),
    ];
    assert_eq!(counted, want.into());
    assert_eq!(store.erased_in(&range(1, 1, 5)).unwrap(), [seq(2), seq(3)]);
    assert_eq!(store.erased_in(&range(1, 4, 5)).unwrap(), []);
    let log = store.log(writer(1)).unwrap();
    let erased: Vec<bool> = log.iter().map(crate::Stored::erased).collect();
    assert_eq!(erased, [false, true, true, false, false, true]);
    // An event that still holds any part of itself is not erased.
    let (mut no_content, mut no_key) = (log[0].clone(), log[0].clone());
    no_content.content = None;
    no_key.commitment_key = None;
    assert!(!no_content.erased() && !no_key.erased());
    let mut payload = log[1].clone();
    payload.payload = Some(crate::payload::PayloadReference {
        name: "p".to_owned(),
        size: 1,
        preview: String::new(),
    });
    assert!(!payload.erased());
}

#[test]
fn a_stored_seq_that_is_none_is_an_error_never_passed_over() {
    assert_eq!(read_seq(3).unwrap(), Seq::new(3).unwrap());
    for n in [0, -1] {
        let e = read_seq(n).unwrap_err();
        assert!(
            matches!(&e, StoreError::Corrupt { what, .. } if *what == format!("seq {n}")),
            "{e:?}"
        );
    }
}
