use super::*;
use crate::act::{Act, Class, record};
use crate::home::Home;
use crate::node::Node;
use crate::node_identity::IdentitySource;
use crate::tests::{CountingFrom, STARTS};
use key::random::OsEntropy;
use record::commitment::CommitmentKey;
use serde_json::json;
use store::{NewEvent, StoredSeat};
use testkit::TempDir;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn seq(n: u64) -> Seq {
    Seq::new(n).unwrap()
}

fn room(n: u8) -> RoomId {
    RoomId::derive(&[n; 32], &[2; 16])
}

fn seat(n: u8) -> SeatId {
    SeatId::derive(&room(1), &[n; 32])
}

fn facts() -> WriterFacts {
    WriterFacts {
        writer: writer(1),
        room: room(1),
        seat: seat(1),
        run: Some("session-1/agent-2".to_owned()),
    }
}

fn event<'a>(
    n: u64,
    class: &'a Provenance,
    stamp: Option<&'a str>,
    flags: &'a [String],
) -> EventFacts<'a> {
    EventFacts {
        seq: seq(n),
        provenance: class,
        timestamp: stamp,
        flags,
    }
}

#[test]
fn every_selector_round_trips_through_the_act_that_records_it() {
    for selector in [
        Selector::Range {
            writer: writer(1),
            first: seq(100),
            last: seq(200),
        },
        Selector::run("session-1/agent-2").unwrap(),
        Selector::Author(seat(1)),
        Selector::Room(room(1)),
        Selector::Writer(writer(2)),
        Selector::provenance("tool_result:Bash").unwrap(),
        Selector::flag("instruction_like").unwrap(),
        Selector::since("2026-01-01T00:00:00Z").unwrap(),
    ] {
        assert_eq!(
            Selector::from_value(&selector.to_value()),
            Some(selector.clone())
        );
        assert!(!selector.describe().is_empty());
    }
}

#[test]
fn a_value_that_is_no_selector_is_none() {
    for bad in [
        json!(null),
        json!({}),
        json!({"by": "nothing"}),
        json!({"by": "range", "writer": "x", "first": 1, "last": 2}),
        json!({"by": "range", "writer": writer(1).to_string(), "first": 0, "last": 2}),
        json!({"by": "range", "writer": writer(1).to_string(), "first": 1}),
        json!({"by": "run", "run": ""}),
        json!({"by": "author", "seat": "x"}),
        json!({"by": "room", "room": 3}),
        json!({"by": "writer", "writer": "x"}),
        json!({"by": "provenance", "class": "nonsense"}),
        json!({"by": "flag", "flag": "Not Plain"}),
        json!({"by": "since", "time": "yesterday"}),
    ] {
        assert_eq!(Selector::from_value(&bad), None, "{bad}");
    }
}

#[test]
fn a_selector_value_that_is_not_plain_is_refused_with_its_reason() {
    assert_eq!(
        Selector::run("two words").unwrap_err().to_string(),
        "a run name is letters, digits and - _ . / :"
    );
    assert!(Selector::run(&"x".repeat(201)).is_err());
    assert!(Selector::flag("UPPER").is_err());
    assert!(Selector::flag("").is_err());
    assert_eq!(
        Selector::provenance("web:x").unwrap_err().to_string(),
        "not a provenance class"
    );
    for bad in ["", "2026", "2026/01/01", "abcd-ef-gh", "2026-01-01 00:00"] {
        assert_eq!(
            Selector::since(bad).unwrap_err().to_string(),
            "a time is RFC 3339, such as 2026-01-01T00:00:00Z",
            "{bad}"
        );
    }
    assert!(std::error::Error::source(&Invalid("x")).is_none());
}

/// Whether `selector` holds a web event of seq `n` in `writer`.
fn holds(selector: &Selector, writer: &WriterFacts, n: u64, flags: &[String]) -> bool {
    let web = Provenance::Web;
    let stamp = Some("2026-03-04T05:06:07.250Z");

    selector.holds(writer, &event(n, &web, stamp, flags))
}

#[test]
fn a_range_holds_its_writer_s_events_from_first_to_last() {
    let range = |a, b| Selector::Range {
        writer: writer(1),
        first: seq(a),
        last: seq(b),
    };
    let there = |s: &Selector, n| holds(s, &facts(), n, &[]);

    assert!(there(&range(100, 200), 100) && there(&range(100, 200), 200));
    assert!(!there(&range(100, 200), 201) && !there(&range(100, 200), 99));
    let other = WriterFacts {
        writer: writer(2),
        ..facts()
    };
    assert!(!holds(&range(100, 200), &other, 150, &[]));
}

#[test]
fn a_run_an_author_a_room_and_a_writer_hold_what_they_name() {
    let here = facts();
    let on = |s: &Selector| holds(s, &here, 1, &[]);

    assert!(on(&Selector::run("session-1/agent-2").unwrap()));
    assert!(!on(&Selector::run("session-1").unwrap()));
    assert!(!holds(
        &Selector::run("session-1/agent-2").unwrap(),
        &WriterFacts {
            run: None,
            ..facts()
        },
        1,
        &[]
    ));
    assert!(on(&Selector::Author(seat(1))) && !on(&Selector::Author(seat(2))));
    assert!(on(&Selector::Room(room(1))) && !on(&Selector::Room(room(2))));
    assert!(on(&Selector::Writer(writer(1))) && !on(&Selector::Writer(writer(2))));
}

#[test]
fn a_provenance_class_and_a_flag_hold_the_events_that_carry_them() {
    let here = facts();
    let flags = vec!["instruction_like".to_owned()];
    let flagged = Selector::flag("instruction_like").unwrap();

    assert!(holds(&Selector::Provenance(Provenance::Web), &here, 1, &[]));
    assert!(!holds(
        &Selector::Provenance(Provenance::File),
        &here,
        1,
        &[]
    ));
    assert!(holds(&flagged, &here, 1, &flags));
    assert!(!holds(&flagged, &here, 1, &[]));
}

#[test]
fn a_time_window_compares_to_the_second_and_holds_no_event_without_a_time() {
    let class = Provenance::Web;
    let since = |t| Selector::since(t).unwrap();
    let stamped = |t| event(1, &class, Some(t), &[]);

    assert!(since("2026-01-01T00:00:00Z").holds(&facts(), &stamped("2026-01-01T00:00:00.500Z")));
    assert!(since("2026-01-01T00:00:00.900Z").holds(&facts(), &stamped("2026-01-01T00:00:00Z")));
    assert!(since("2026-01-01T00:00:00Z").holds(&facts(), &stamped("2027-01-01T00:00:00Z")));
    assert!(!since("2026-01-01T00:00:01Z").holds(&facts(), &stamped("2026-01-01T00:00:00.999Z")));
    assert!(since("2026-01-01").holds(&facts(), &stamped("2026-01-01T00:00:00Z")));
    assert!(!since("2026-01-01T00:00:00Z").holds(&facts(), &event(1, &class, None, &[])));
}

#[test]
fn a_time_window_reads_an_offset_as_the_instant_it_names() {
    let class = Provenance::Web;

    // 10:00+05:00 is 05:00Z, not 10:00Z; 10:00-05:00 is 15:00Z; a date
    // alone is midnight Z; a fraction of a second is dropped.
    for (window, stamp, held) in [
        ("2026-01-01T10:00:00+05:00", "2026-01-01T05:00:00Z", true),
        ("2026-01-01T10:00:00+05:00", "2026-01-01T04:59:59Z", false),
        ("2026-01-01T10:00:00Z", "2026-01-01T05:00:00Z", false),
        ("2026-01-01T10:00:00-05:00", "2026-01-01T15:00:00Z", true),
        ("2026-01-01T10:00:00-05:00", "2026-01-01T14:59:59Z", false),
        ("2026-01-01T10:00:00.750Z", "2026-01-01T10:00:00Z", true),
        ("2026-01-01T10:00:01Z", "2026-01-01T10:00:00.999Z", false),
        (
            "2026-01-01T10:00:00.5+05:00",
            "2026-01-01T05:00:00.1Z",
            true,
        ),
        ("2026-01-01T05:00:00Z", "2026-01-01T10:00:00+05:00", true),
        ("2026-01-01T05:00:01Z", "2026-01-01T10:00:00+05:00", false),
        ("2026-01-01T12:00:00Z", "2026-01-01T08:00:00-04:00", true),
        ("2026-01-01T12:00:01Z", "2026-01-01T08:00:00-04:00", false),
        ("2026-03-01", "2026-03-01T00:00:00Z", true),
        ("2026-03-01", "2026-02-28T23:59:59Z", false),
        ("2026-04-30", "2026-04-30T00:00:00Z", true),
        ("2027-01-01", "2027-01-01T05:30:00+05:30", true),
        ("2027-01-01", "2026-12-31T23:59:59Z", false),
        ("2024-03-01", "2024-02-29T23:59:59-00:01", true),
    ] {
        let event = event(1, &class, Some(stamp), &[]);

        let in_window = Selector::since(window).unwrap().holds(&facts(), &event);

        assert_eq!(in_window, held, "{stamp} since {window}");
    }
}

#[test]
fn a_time_that_is_no_instant_is_refused_and_a_stamp_that_is_none_is_held_by_no_window() {
    let class = Provenance::Web;

    for bad in [
        "2026-13-01",
        "2026-00-10",
        "2026-02-30",
        "2026-04-31",
        "2026-01-32",
        "2026-01-01T24:00:00Z",
        "2026-01-01T10:60:00Z",
        "2026-01-01T10:00:61Z",
        "2026-01-01T10:00:00+24:00",
        "2026-01-01T10:00:00+05:60",
        "2026-01-01T10:00:00+0500",
        "2026-01-01T10:00:00+05",
        "2026-01-01T10:00",
        "2026-01-01T10:00:00.Z",
        "2026-01-01T10:00:00Zjunk",
        "2026-01-01x",
        "2026-01-01T10:00:00ZZ",
    ] {
        assert!(Selector::since(bad).is_err(), "{bad}");
    }
    let window = Selector::since("2026-01-01").unwrap();
    for stamp in ["garbage", "2026-01-01T10:00:00+25:00", "2026-1-01"] {
        assert!(
            !window.holds(&facts(), &event(1, &class, Some(stamp), &[])),
            "{stamp}"
        );
    }
}

struct Fixture {
    dir: TempDir,
    home: Home,
    store: Store,
    node: Node,
    ingest: StoredSeat,
}

fn line(n: u8, class: Provenance, stamp: &str) -> NewEvent {
    NewEvent {
        kind: EventKind::TranscriptLine,
        provenance: class,
        content: json!({"text": format!("line {n}")}),
        commitment_key: CommitmentKey::from_bytes([n; 32]),
        transcript_timestamp: Some(stamp.to_owned()),
    }
}

/// A node with an ingest seat holding two lines, the second a web
/// result, and a run recorded for it.
fn fixture() -> Fixture {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("machine-id"), "first").unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![dir.path().join("machine-id")]));
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut CountingFrom(STARTS[0])).unwrap();
    let ingest = node
        .certify_ingest_seat(&home, &mut store, &mut OsEntropy)
        .unwrap();
    store
        .append(
            ingest.writer,
            &[
                line(1, Provenance::User, "2025-12-31T23:59:59Z"),
                line(2, Provenance::Web, "2026-02-01T00:00:00Z"),
            ],
        )
        .unwrap();
    store
        .add_run(&store::IngestedRun {
            writer: ingest.writer,
            path: "/t/session-9.jsonl".to_owned(),
            harness_session: "session-9".to_owned(),
            agent_id: None,
        })
        .unwrap();

    Fixture {
        dir,
        home,
        store,
        node,
        ingest,
    }
}

impl Fixture {
    fn act(&mut self, act: &Act) {
        record(&mut self.store, &self.node, act, &[], &mut OsEntropy).unwrap();
    }

    fn at(&self, n: u64) -> Address {
        Address::new(self.ingest.writer, seq(n))
    }

    fn quarantine(&self) -> Quarantine<'_> {
        Quarantine::load(&self.store, self.node.personal_room()).unwrap()
    }

    /// The writers of the device seats the node has had once its identity
    /// changed `changes` times, in the order of those changes.
    fn after_changes(&mut self, changes: usize) -> Vec<WriterId> {
        let mut chain = vec![self.node.device_writer()];
        for nth in 1..=changes {
            self.change_node_identity(nth);
            chain.push(self.node.device_writer());
        }
        assert!(
            chain.is_sorted_by(|a, b| a > b),
            "the ids run the other way"
        );

        chain
    }

    /// Starts the home on another machine, its `nth`, so its node identity
    /// changes (REC-24).
    fn change_node_identity(&mut self, nth: usize) {
        std::fs::write(self.dir.path().join("machine-id"), format!("machine {nth}")).unwrap();
        self.node =
            Node::open(&self.home, &mut self.store, &mut CountingFrom(STARTS[nth])).unwrap();
    }
}

#[test]
fn nothing_is_quarantined_until_an_act_adds_a_selector() {
    let f = fixture();

    let q = f.quarantine();

    assert!(q.set().is_empty());
    assert!(!q.holds(f.at(1)).unwrap());
    assert!(!q.holds(f.at(2)).unwrap());
}

#[test]
fn an_added_selector_holds_its_events_and_those_recorded_later() {
    let mut f = fixture();
    f.act(&Act::QuarantineAdd {
        selector: Selector::Provenance(Provenance::Web),
        reason: "suspect content".to_owned(),
        class: Class::Cut,
        seen: Vec::new(),
    });
    f.act(&Act::QuarantineAdd {
        selector: Selector::run("session-9").unwrap(),
        reason: "a bad run".to_owned(),
        class: Class::Cut,
        seen: Vec::new(),
    });
    let q = f.quarantine();
    assert_eq!(q.set().active().len(), 2);
    assert_eq!(q.set().active()[0].reason, "suspect content");
    // The run selector holds every event of the run's writer.
    assert!(q.holds(f.at(1)).unwrap() && q.holds(f.at(2)).unwrap());
    drop(q);

    f.act(&Act::QuarantineRelease {
        selector: Selector::run("session-9").unwrap(),
    });
    f.store
        .append(
            f.ingest.writer,
            &[
                line(3, Provenance::Web, "2026-03-01T00:00:00Z"),
                line(4, Provenance::User, "2026-03-01T00:00:00Z"),
            ],
        )
        .unwrap();

    let q = f.quarantine();
    assert_eq!(q.set().active().len(), 1);
    assert!(!q.holds(f.at(1)).unwrap(), "released with its selector");
    assert!(q.holds(f.at(2)).unwrap());
    assert!(q.holds(f.at(3)).unwrap(), "recorded after the act");
    assert!(!q.holds(f.at(4)).unwrap());
    assert!(!q.holds(f.at(9)).unwrap(), "an event that is not there");
    let nowhere = Address::new(writer(9), seq(1));
    assert!(!q.holds(nowhere).unwrap(), "a writer with no seat");
}

#[test]
fn a_range_or_writer_selector_holds_an_event_of_a_writer_with_no_seat() {
    let mut f = fixture();
    let seatless = writer(9);
    f.act(&Act::QuarantineAdd {
        selector: Selector::Range {
            writer: seatless,
            first: seq(5),
            last: seq(7),
        },
        reason: "a range".to_owned(),
        class: Class::Cut,
        seen: Vec::new(),
    });
    f.act(&Act::QuarantineAdd {
        selector: Selector::Writer(writer(8)),
        reason: "a writer".to_owned(),
        class: Class::Cut,
        seen: Vec::new(),
    });
    f.act(&Act::QuarantineAdd {
        selector: Selector::Author(seat(1)),
        reason: "an author, which needs the seat".to_owned(),
        class: Class::Cut,
        seen: Vec::new(),
    });
    let q = f.quarantine();
    let at = |w: WriterId, n| Address::new(w, seq(n));

    assert!(q.holds(at(seatless, 5)).unwrap() && q.holds(at(seatless, 7)).unwrap());
    assert!(!q.holds(at(seatless, 4)).unwrap() && !q.holds(at(seatless, 8)).unwrap());
    assert!(!q.holds(at(writer(7), 6)).unwrap(), "another writer");
    assert!(q.holds(at(writer(8), 1)).unwrap() && q.holds(at(writer(8), 99)).unwrap());
    assert!(!q.set().names(f.at(1)), "a seat selector names no address");
}

#[test]
fn an_act_that_does_not_parse_adds_and_releases_nothing() {
    let mut f = fixture();
    let device = f.node.device_writer();
    let odd = |content: Value| NewEvent {
        kind: EventKind::PrincipalAct,
        provenance: Provenance::Operator,
        content,
        commitment_key: CommitmentKey::from_bytes([77; 32]),
        transcript_timestamp: None,
    };
    f.store
        .append(
            device,
            &[
                odd(json!({"act": ADD, "selector": {"by": "nothing"}})),
                odd(json!({"act": "counter_ack", "selector": Selector::Room(room(1)).to_value()})),
                odd(json!({"act": ADD, "selector": Selector::Writer(writer(1)).to_value()})),
                odd(json!({"act": RELEASE, "selector": Selector::Writer(writer(2)).to_value()})),
            ],
        )
        .unwrap();

    let set = f.quarantine().set().clone();

    assert_eq!(set.active().len(), 1);
    assert_eq!(set.active()[0].reason, "");
}

/// I5: a widening quarantine whose selector does not read is there by the
/// range of its act, which a release names to take it back.
#[test]
fn a_widening_quarantine_that_does_not_read_is_listed_by_its_act_until_released() {
    let mut f = fixture();
    let device = f.node.device_writer();
    let unread = json!({"act": ADD, "class": Class::Widening.as_str(), "selector": {}});
    let recorded = f
        .store
        .append(
            device,
            &[NewEvent {
                kind: EventKind::PrincipalAct,
                provenance: Provenance::Operator,
                content: unread,
                commitment_key: CommitmentKey::from_bytes([77; 32]),
                transcript_timestamp: None,
            }],
        )
        .unwrap();
    let its_act = Selector::Range {
        writer: device,
        first: recorded[0].seq,
        last: recorded[0].seq,
    };

    let held: Vec<Selector> = f
        .quarantine()
        .set()
        .active()
        .iter()
        .map(|a| a.selector.clone())
        .collect();
    assert_eq!(held, std::slice::from_ref(&its_act));
    let act = Address::new(device, recorded[0].seq);
    let unread = |f: &Fixture| f.quarantine().set().unread_widening_quarantine();
    assert_eq!(unread(&f), Some(act));

    f.act(&Act::QuarantineRelease { selector: its_act });
    assert!(f.quarantine().set().is_empty());
    assert_eq!(unread(&f), None);
}

#[test]
fn a_quarantine_that_reads_is_no_unread_widening_quarantine() {
    let mut f = fixture();
    for class in [Class::Cut, Class::Widening] {
        f.act(&Act::QuarantineAdd {
            selector: Selector::Writer(f.ingest.writer),
            reason: "forensics".to_owned(),
            class,
            seen: Vec::new(),
        });
    }

    assert_eq!(f.quarantine().set().active().len(), 2);
    assert_eq!(f.quarantine().set().unread_widening_quarantine(), None);
}

#[test]
fn a_quarantine_changes_no_origin() {
    let mut f = fixture();
    let before = crate::origin::derive(&f.store, &f.node.device().public()).unwrap();

    f.act(&Act::QuarantineAdd {
        selector: Selector::Writer(f.ingest.writer),
        reason: "forensics".to_owned(),
        class: Class::Cut,
        seen: Vec::new(),
    });

    assert_eq!(
        crate::origin::derive(&f.store, &f.node.device().public()).unwrap(),
        before
    );
}

/// One selector of each kind, each matching the act at `act`, then one of
/// each kind that does not.
fn selectors_for_an_act(at: &WriterFacts, act: Seq) -> [Vec<Selector>; 2] {
    let range = |writer, first, last| Selector::Range {
        writer,
        first,
        last,
    };
    let later = Seq::new(act.get() + 1).unwrap();

    [
        vec![
            range(at.writer, Seq::FIRST, act),
            Selector::Author(at.seat),
            Selector::Room(at.room),
            Selector::Writer(at.writer),
            Selector::Provenance(Provenance::Operator),
        ],
        vec![
            range(at.writer, later, later),
            range(writer(9), Seq::FIRST, act),
            Selector::run("session-9").unwrap(),
            Selector::Author(seat(9)),
            Selector::Room(room(9)),
            Selector::Writer(writer(9)),
            Selector::Provenance(Provenance::Web),
            Selector::flag("instruction_like").unwrap(),
            Selector::since("2000-01-01").unwrap(),
        ],
    ]
}

#[test]
fn an_act_is_matched_as_an_operator_event_with_no_transcript_timestamp_and_no_flag() {
    let device = WriterFacts {
        run: None,
        ..facts()
    };
    let [matching, others] = selectors_for_an_act(&device, seq(4));

    for selector in matching {
        assert!(selector.matches_act(&device, seq(4)), "{selector:?}");
    }
    for selector in others {
        assert!(!selector.matches_act(&device, seq(4)), "{selector:?}");
    }
}

/// What a selector reads of the node's device seat in its personal room.
fn device(f: &Fixture) -> WriterFacts {
    let stored = f.store.seat(f.node.device_writer()).unwrap().unwrap();

    WriterFacts::of_seat(&stored, None)
}

/// What a selector matches of the principal's acts is one question, whether
/// recall asks it of the record or a restore block of the acts it read.
#[test]
fn a_selector_matches_an_act_exactly_when_recall_finds_it_quarantined() {
    let mut f = fixture();
    let device = device(&f);
    let act = record(&mut f.store, &f.node, &Act::CaptureOff, &[], &mut OsEntropy).unwrap();

    for selector in selectors_for_an_act(&device, act.seq).concat() {
        f.act(&Act::QuarantineAdd {
            selector: selector.clone(),
            reason: String::new(),
            class: Class::Cut,
            seen: Vec::new(),
        });

        let quarantined = f.quarantine().holds(act).unwrap();

        assert_eq!(
            quarantined,
            selector.matches_act(&device, act.seq),
            "{selector:?}"
        );
        f.act(&Act::QuarantineRelease { selector });
    }
}

#[test]
fn what_a_selector_reads_of_a_seat_s_writer_is_its_id_room_seat_and_run() {
    let f = fixture();
    let stored = f.store.seat(f.node.device_writer()).unwrap().unwrap();

    let facts = WriterFacts::of_seat(&stored, Some("s1".to_owned()));

    let run = Some("s1".to_owned());
    let (writer, room, seat) = (stored.writer, stored.room, stored.seat);
    assert_eq!(
        facts,
        WriterFacts {
            writer,
            room,
            seat,
            run
        }
    );
}

#[test]
fn a_node_identity_change_keeps_the_acts_of_the_device_seat_it_replaced() {
    let mut f = fixture();
    let old = f.node.device_writer();
    let selector = Selector::Provenance(Provenance::Web);
    f.act(&Act::QuarantineAdd {
        selector: selector.clone(),
        reason: "before".to_owned(),
        class: Class::Cut,
        seen: Vec::new(),
    });
    f.change_node_identity(1);
    assert_ne!(f.node.device_writer(), old);

    let devices = device_writers(&f.store, f.node.personal_room()).unwrap();

    assert_eq!(devices, [old, f.node.device_writer()]);
    assert!(f.quarantine().holds(f.at(2)).unwrap(), "still quarantined");
    let set = f.quarantine().set().clone();
    assert_eq!(set.active()[0].writer, old, "the seat that holds the act");
    f.act(&Act::QuarantineRelease { selector });
    assert!(
        !f.quarantine().holds(f.at(2)).unwrap(),
        "released by the new seat"
    );
}

#[test]
fn a_device_seat_replaced_another_when_its_log_begins_with_a_node_identity_change() {
    let mut f = fixture();
    let genesis = f.node.device_writer();
    f.change_node_identity(1);
    let replaced = |writer| node_identity_change(&f.store, writer).unwrap().is_some();

    assert!(replaced(f.node.device_writer()));
    assert!(!replaced(genesis));
    assert!(!replaced(writer(9)), "a writer with no event");
}

/// SEC-12: which quarantines are in force depends on the order of the
/// acts, so each device seat comes after the one it replaced.
#[test]
fn device_writers_follow_the_node_identity_changes_whatever_their_ids() {
    let mut f = fixture();
    let chain = f.after_changes(3);

    let devices = device_writers(&f.store, f.node.personal_room()).unwrap();

    assert_eq!(devices, chain);
}

#[test]
fn a_second_device_seat_whose_node_identity_change_does_not_read_keeps_its_place() {
    let mut f = fixture();
    let chain = f.after_changes(2);
    let conn = rusqlite::Connection::open(f.home.store()).unwrap();
    let damage = "UPDATE events SET content = '{}' WHERE writer = ?1 AND seq = 1";
    assert_eq!(conn.execute(damage, [chain[1].to_string()]).unwrap(), 1);

    let devices = device_writers(&f.store, f.node.personal_room()).unwrap();

    assert_eq!(devices, chain);
}

/// A record that lost a device seat, or whose node identity change event
/// is damaged, still orders the seats it holds.
#[test]
fn a_node_identity_change_counts_from_the_nearest_seat_it_can_be_followed_to() {
    let [genesis, second, third, damaged, after, lost, one, other] =
        [1, 2, 3, 4, 5, 6, 7, 8].map(writer);
    let replaced = BTreeMap::from([
        (second, Some(genesis)),
        (third, Some(second)),
        (damaged, None),
        (after, Some(damaged)),
        (lost, Some(writer(9))),
        (one, Some(other)),
        (other, Some(one)),
    ]);
    let changes = |writer| changes_to(writer, &replaced);

    assert_eq!([genesis, second, third].map(changes), [0, 1, 2]);
    assert_eq!([damaged, after].map(changes), [1, 2]);
    assert_eq!(changes(lost), 1, "it replaced a seat the store lacks");
    assert_eq!(
        [one, other].map(changes),
        [replaced.len(); 2],
        "each names the other"
    );
}

#[test]
fn a_quarantine_a_later_device_seat_added_again_is_in_force() {
    let mut f = fixture();
    let selector = Selector::Provenance(Provenance::Web);
    let add = Act::QuarantineAdd {
        selector: selector.clone(),
        reason: String::new(),
        class: Class::Cut,
        seen: Vec::new(),
    };
    f.act(&add);
    f.change_node_identity(1);
    f.act(&Act::QuarantineRelease { selector });
    assert!(f.quarantine().set().is_empty(), "released");
    f.change_node_identity(2);
    f.act(&add);
    f.change_node_identity(3);

    assert!(f.quarantine().holds(f.at(2)).unwrap());
}

#[test]
fn a_device_seat_of_another_room_holds_no_quarantine_of_this_node() {
    let f = fixture();

    let devices = device_writers(&f.store, room(7)).unwrap();

    assert!(devices.is_empty());
}
