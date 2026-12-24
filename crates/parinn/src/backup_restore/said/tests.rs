use std::collections::BTreeSet;

use administration::backup_restore::{Done, Plan};
use administration::pin::{Pin, Version};
use administration::refused_segment::{RefusedSegment, SegmentRefusalReason};
use record::digest::RecordDigest;
use record::id::{Address, RoomId, SeatId, Seq, WriterId};
use serde_json::{Value, json};
use store::{Reinstate, Reinstated, Segment, StoredSeat};

use super::*;

fn writer(n: u8) -> WriterId {
    WriterId::derive(&[n; 32])
}

fn seq(n: u64) -> Seq {
    Seq::new(n).unwrap()
}

fn range(n: u8, last: u64) -> Reinstate {
    Reinstate {
        writer: writer(n),
        first: seq(1),
        last: seq(last),
    }
}

fn room(n: u8) -> RoomId {
    RoomId::derive(&[n; 32], &[n; 16])
}

fn seat(n: u8) -> StoredSeat {
    let room = room(9);
    StoredSeat {
        writer: writer(n),
        seat: SeatId::derive(&room, &[n; 32]),
        room,
        certificate: Value::Null,
    }
}

fn refused(n: u8, first: u64, last: u64, reason: SegmentRefusalReason) -> RefusedSegment {
    RefusedSegment {
        segment: Segment {
            writer: writer(n),
            first: seq(first),
            last: seq(last),
            format_version: 1,
            closed: true,
        },
        digest: RecordDigest::ZERO,
        reason,
    }
}

fn pin(text: &str) -> Pin {
    Pin {
        writer: writer(6),
        seq: seq(3),
        current: seq(5),
        room: "r".to_owned(),
        pin_type: "constraint".to_owned(),
        priority: 2,
        text: text.to_owned(),
        earlier: vec![Version {
            seq: seq(3),
            text: "Never push.".to_owned(),
        }],
    }
}

/// A plan that says something in every line.
fn full() -> Plan {
    Plan {
        reinstated: Reinstated {
            seats: vec![seat(1), seat(2), seat(3)],
            ranges: vec![range(1, 50), range(2, 40)],
        },
        events: 90,
        rooms: BTreeSet::from([room(9)]),
        already_held: 40,
        refused_segments: vec![
            refused(4, 5, 9, SegmentRefusalReason::ClaimsWriterOfThisNode),
            refused(5, 1, 4, SegmentRefusalReason::SecondEventAtOneSeq),
            refused(7, 1, 1, SegmentRefusalReason::UnsupportedVersion),
        ],
        pins_not_restoring: vec![pin("Never push to main.").into()],
        ..Plan::default()
    }
}

fn said(plan: &Plan) -> Said<'_> {
    Said {
        copy: "/copy",
        plan,
        index_checked: true,
    }
}

fn done() -> Done {
    let at = |n| Address::new(writer(0), seq(n));
    Done {
        act: at(12),
        arrivals: vec![at(13), at(14)],
    }
}

/// `text` with each writer id written `W` and its number, and each room id
/// `R` and its own, for reading.
fn short(text: &str) -> String {
    (0..=30).fold(text.to_owned(), |text, n| {
        text.replace(&writer(n).to_string(), &format!("W{n}"))
            .replace(&room(n).to_string(), &format!("R{n}"))
    })
}

/// The lines a preview says of the full plan but the first and the last.
const LINES: &str = "already held by this node: 40 events; content purged here stays purged
would refuse segment W4:5-9 and every later one of that writer: claims a writer of this node; this parinn cannot reinstate this node's own writers yet
would refuse segment W5:1-4 and every later one of that writer: second event at one seq; once it is refused, every later parinn verify reports the integrity status refused and exits 3
would refuse segment W7:1-1 and every later one of that writer: unsupported format version
to recall what a refused segment holds, make this backup restore in a new home: PARINN_HOME names its directory
pins of the copy that will not restore to any agent here:
  W6:3 v2 constraint 2: Never push to main.";

/// What a preview says where a segment claims a writer of this node.
const SET_BACK: &str = "if this home was set back to an earlier state, do not pass --yes here, but \
     make this backup restore in a new home: what --yes records here can make every later parinn \
     verify report the integrity status refused and exit 3";

const COUNTED: &str = "90 events of 2 writers, W1:1-50, W2:1-40, and 1 seat that holds no event: \
     they count as received, stay untrusted for agents here, and no principal act among them takes effect here";

#[test]
fn a_preview_says_what_it_would_do_and_how_to_do_it() {
    let plan = full();

    assert_eq!(
        short(&said(&plan).lines(false)),
        format!(
            "a backup restore from /copy would reinstate {COUNTED}\n{LINES}\n\
             while a backup restore runs, this home takes no other write: other parinn processes \
             wait for theirs, or fail it\n{SET_BACK}\n\
             pass --yes to make this backup restore"
        )
    );
}

#[test]
fn a_confirmed_one_says_what_it_does_and_then_what_it_recorded() {
    let plan = full();
    let said = said(&plan);

    let lines = LINES.replace("would refuse segment", "refuses segment");
    assert_eq!(
        short(&said.lines(true)),
        format!("a backup restore from /copy reinstates {COUNTED}\n{lines}")
    );
    let named = "to recall what it reinstated, name the room it lies in, as in parinn event search WORDS \
                 --room ID: R9";
    assert_eq!(
        short(&said.made(Some(&done()))),
        format!(
            "made the backup restore, principal act W0:12, arrival events W0:13, W0:14\n{named}"
        )
    );
    let silent = Done {
        arrivals: Vec::new(),
        ..done()
    };
    assert_eq!(
        short(&said.made(Some(&silent))),
        format!("made the backup restore, principal act W0:12\n{named}")
    );
}

/// `parinn event search` reads this node's personal room, where none of them
/// lies, unless a person names another.
#[test]
fn a_made_one_names_every_room_it_brought_events_to_and_none_without_events() {
    let made = |rooms: BTreeSet<RoomId>| {
        let plan = Plan { rooms, ..full() };
        let (made, planned) = (said(&plan).made(Some(&done())), said(&plan).json());
        let lines = made.lines().skip(1).map(short).collect::<Vec<_>>();
        (lines, object(&planned)["reinstates"]["rooms"].clone())
    };
    let rooms: BTreeSet<_> = (1..=25).map(room).collect();
    let ids: Vec<_> = rooms.iter().map(ToString::to_string).collect();

    let line = format!(
        "to recall what it reinstated, name the room it lies in, as in parinn event search WORDS --room ID: {}",
        short(&ids.join(", "))
    );
    assert_eq!(made(rooms), (vec![line], json!(ids)));
    assert_eq!(made(BTreeSet::new()), (Vec::new(), json!([])));
}

#[test]
fn a_line_that_would_say_nothing_is_left_out() {
    let plan = Plan {
        reinstated: Reinstated {
            seats: vec![seat(1)],
            ranges: vec![range(1, 2)],
        },
        events: 2,
        ..Plan::default()
    };

    assert_eq!(
        short(&said(&plan).lines(true)),
        "a backup restore from /copy reinstates 2 events of 1 writer, W1:1-2: \
         they count as received, stay untrusted for agents here, and no principal act among them takes effect here"
    );
}

#[test]
fn seats_that_hold_no_event_are_counted_apart() {
    let plan = Plan {
        reinstated: Reinstated {
            seats: vec![seat(1), seat(2)],
            ranges: Vec::new(),
        },
        ..Plan::default()
    };

    assert_eq!(
        said(&plan).lines(true),
        "a backup restore from /copy reinstates 2 seats that hold no event"
    );
}

#[test]
fn a_plan_that_only_refuses_offers_to_record_the_refusals() {
    let plan = Plan {
        reinstated: Reinstated::default(),
        events: 0,
        pins_not_restoring: Vec::new(),
        ..full()
    };

    let shown = said(&plan).lines(false);

    assert!(
        shown.starts_with("a backup restore from /copy would reinstate nothing\nalready held"),
        "{shown}"
    );
    assert!(
        shown.ends_with(&format!(
            "\n{SET_BACK}\nthere is nothing to reinstate: --yes would only record the refusals"
        )),
        "{shown}"
    );
    assert_eq!(
        said(&plan).made(None),
        "recorded the refusals; there is nothing to reinstate, so no principal act is taken"
    );
}

/// REC-21: only what a backup restore records of a home's own writers can
/// stand where the copy holds another event, and only a preview can warn.
#[test]
fn a_home_set_back_is_warned_of_only_where_a_segment_claims_a_writer_of_this_node() {
    let claims = refused(4, 1, 2, SegmentRefusalReason::ClaimsWriterOfThisNode);
    let second_event = refused(5, 1, 4, SegmentRefusalReason::SecondEventAtOneSeq);
    let plan = |refused_segments: Vec<RefusedSegment>| Plan {
        refused_segments,
        ..full()
    };
    let warned = |plan: &Plan, confirmed| said(plan).lines(confirmed).matches(SET_BACK).count();

    let both = plan(vec![claims.clone(), claims, second_event.clone()]);
    assert_eq!((warned(&both, false), warned(&both, true)), (1, 0));
    assert_eq!(warned(&plan(vec![second_event]), false), 0);
}

#[test]
fn one_event_and_one_seat_are_counted_as_one() {
    let plan = Plan {
        reinstated: Reinstated {
            seats: vec![seat(1), seat(2)],
            ranges: vec![range(1, 1)],
        },
        events: 1,
        already_held: 1,
        ..Plan::default()
    };

    assert_eq!(
        short(&said(&plan).lines(true)),
        "a backup restore from /copy reinstates 1 event of 1 writer, W1:1-1, and 1 seat that \
         holds no event: it counts as received, stays untrusted for agents here, and takes no effect here if it is a principal act\n\
         already held by this node: 1 event; content purged here stays purged"
    );
}

/// A new home takes in a segment refused here for either reason.
#[test]
fn a_new_home_is_advised_once_whatever_a_segment_is_refused_for() {
    let claims = refused(4, 1, 2, SegmentRefusalReason::ClaimsWriterOfThisNode);
    let second_event = refused(5, 1, 4, SegmentRefusalReason::SecondEventAtOneSeq);
    let advised = |refused_segments: Vec<RefusedSegment>| {
        let plan = Plan {
            refused_segments,
            ..full()
        };
        let shown = said(&plan).lines(false);
        shown.matches("\nto recall what a refused segment").count()
    };

    assert_eq!(advised(vec![claims.clone(), second_event.clone()]), 1);
    assert_eq!(advised(vec![claims]), 1);
    assert_eq!(advised(vec![second_event]), 1);
    assert_eq!(advised(Vec::new()), 0);
}

#[test]
fn a_copy_that_brings_nothing_says_so_in_one_line() {
    let held = Plan {
        already_held: 40,
        ..Plan::default()
    };
    let refusing = Plan {
        reinstated: Reinstated::default(),
        ..full()
    };

    assert_eq!(
        said(&held).nothing().unwrap(),
        "this node holds every event of the copy at /copy already, and content purged here stays \
         purged: there is nothing to reinstate"
    );
    assert_eq!(said(&refusing).nothing(), None);
    assert_eq!(said(&full()).nothing(), None);
}

/// ENG-03: the check that was skipped is no passed one.
#[test]
fn a_search_index_not_derived_in_time_is_said_to_be_unchecked() {
    let plan = full();
    let said = Said {
        index_checked: false,
        ..said(&plan)
    };

    let shown = said.lines(false);

    assert!(
        shown.contains(
            "\nthe copy's search index is unchecked, as it was not derived again in time\nwhile a"
        ),
        "{shown}"
    );
    assert_eq!(object(&said.json())["index_checked"], false);
}

#[test]
fn the_ranges_of_many_writers_are_cut_and_every_pin_is_named() {
    let plan = Plan {
        reinstated: Reinstated {
            seats: Vec::new(),
            ranges: (1..=22).map(|n| range(n, 1)).collect(),
        },
        events: 22,
        pins_not_restoring: vec![pin("p").into(); 25],
        ..Plan::default()
    };

    let shown = short(&said(&plan).lines(false));

    assert!(
        shown.contains("W19:1-1, W20:1-1 and 2 more: they"),
        "{shown}"
    );
    assert_eq!(shown.matches("\n  W6:3 v2 constraint 2: p").count(), 25);
}

/// SEC-06: the copy may be another node's, and its path anyone's.
#[test]
fn nothing_of_the_copy_reaches_a_terminal_raw() {
    let hostile = Pin {
        pin_type: "constraint\u{9b}2J".to_owned(),
        ..pin("a\u{1b}[2Jb\nc\u{202e}d")
    };
    let plan = Plan {
        pins_not_restoring: vec![hostile.clone().into()],
        ..full()
    };
    let said = Said {
        copy: "/co\u{202e}py",
        ..said(&plan)
    };

    let (text, as_json) = (said.lines(false), said.json());
    let outcome = said.outcome(Some(&done()));

    assert!(
        text.starts_with("a backup restore from /co<U+202E>py would"),
        "{text}"
    );
    let shown = "constraint<U+009B>2J 2: a<U+001B>[2Jb<U+000A>c<U+202E>d\n";
    assert!(text.contains(shown), "{text}");
    for shown in [&text, &as_json, &outcome] {
        assert!(!shown.contains(['\u{1b}', '\u{9b}', '\u{202e}']), "{shown}");
    }
    for object in [object(&as_json), object(&outcome)] {
        assert_eq!(object["backup"], "/co\u{202e}py");
    }
    let read = object(&as_json);
    assert_eq!(read["pins_not_restoring"][0]["text"], hostile.text);
    let held = Said {
        plan: &Plan::default(),
        ..said
    };
    let line = held.nothing().unwrap();
    assert!(line.contains("at /co<U+202E>py already"), "{line}");
}

fn object(line: &str) -> Value {
    serde_json::from_str(line).unwrap()
}

#[test]
fn a_plan_as_json_holds_all_that_the_lines_say() {
    let plan = full();
    let digest = RecordDigest::ZERO.to_string();
    let refused = |n, first, last, reason| {
        json!({"writer": writer(n).to_string(), "first": first, "last": last,
               "digest": digest, "reason": reason})
    };

    let expected = json!({
        "backup": "/copy",
        "made": false,
        "reinstates": {
            "events": 90, "writers": 2, "seats": 3,
            "ranges": [format!("{}:1-50", writer(1)), format!("{}:1-40", writer(2))],
            "rooms": [room(9).to_string()],
        },
        "already_held": 40,
        "first_refused_segments": [
            refused(4, 5, 9, "claims a writer of this node"),
            refused(5, 1, 4, "second event at one seq"),
            refused(7, 1, 1, "unsupported format version"),
        ],
        "pins_not_restoring": [{
            "address": format!("{}:3", writer(6)), "version": 2, "type": "constraint",
            "priority": 2, "text": "Never push to main.",
        }],
        "index_checked": true,
    });
    assert_eq!(object(&said(&plan).json()), expected);
}

#[test]
fn an_outcome_as_json_names_the_act_and_the_arrival_events_or_none() {
    let plan = full();
    let said = said(&plan);

    let (made, refused) = (said.outcome(Some(&done())), said.outcome(None));

    let at = |n: u64| format!("{}:{n}", writer(0));
    assert_eq!(
        object(&made),
        json!({"backup": "/copy", "made": true, "act": at(12), "arrival_events": [at(13), at(14)]})
    );
    assert_eq!(
        object(&refused),
        json!({"backup": "/copy", "made": false, "act": null, "arrival_events": []})
    );
}
