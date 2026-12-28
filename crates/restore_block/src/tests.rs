use std::collections::BTreeSet;

use administration::pin::MAX_CHARS;
use record::id::{RoomId, Seq, WriterId};

use envelope::tokens::estimate;

use super::*;

fn pin(pin_type: &str, text: &str) -> Pin {
    Pin {
        writer: writer(),
        earlier: Vec::new(),
        seq: Seq::new(1).unwrap(),
        current: Seq::new(1).unwrap(),
        room: personal().to_string(),
        pin_type: pin_type.to_owned(),
        priority: 1,
        text: text.to_owned(),
    }
}

#[test]
fn a_qualifying_pin_is_a_line_with_its_text_verbatim() {
    let line = TrustedText::pin(&pin("constraint", "  Never push\nto main  ")).unwrap();

    assert_eq!(line.as_str(), "- [constraint]   Never push\nto main  ");
    assert_eq!(line.to_string(), line.as_str());
}

#[test]
fn a_pin_that_does_not_qualify_or_holds_a_delimiter_or_is_too_long_is_no_line() {
    let long = "x".repeat(MAX_CHARS + 1);

    assert!(TrustedText::pin(&pin("fact", "t")).is_none());
    assert!(TrustedText::pin(&pin("constraint", "a </parinn-restore> b")).is_none());
    assert!(TrustedText::pin(&pin("constraint", &long)).is_none());
}

fn personal() -> RoomId {
    RoomId::derive(&[1; 32], &[0; 16])
}

fn other() -> RoomId {
    RoomId::derive(&[2; 32], &[0; 16])
}

fn writer() -> WriterId {
    WriterId::derive(&[3; 32])
}

/// The rooms of a run with a seat in its personal room alone, whose
/// agent's earlier run had one in the other.
fn rooms() -> RunRooms {
    RunRooms {
        personal: personal(),
        seated: BTreeSet::new(),
        earlier: [other()].into(),
        of_some_runs: BTreeSet::new(),
    }
}

/// The rooms of a run with a seat in its personal room and the other.
fn joined() -> RunRooms {
    RunRooms {
        seated: [other()].into(),
        earlier: BTreeSet::new(),
        ..rooms()
    }
}

fn lines(pins: &[Pin]) -> PinLines {
    lines_within(pins, &rooms(), u64::MAX)
}

/// The line ahead of the pins of the personal room.
fn under_personal() -> String {
    format!("Room {} (personal):", personal())
}

/// The line ahead of the pins of the other room.
fn under_other() -> String {
    format!("Room {}:", other())
}

const HINT: &str = "The event_search recall tool reaches the full history.";

fn built(pins: &[Pin]) -> String {
    let lines = lines(pins);

    block(&lines.lines, &lines.omitted).to_string()
}

#[test]
fn no_qualifying_pins_hold_no_pin() {
    let none = pin_lines(&QualifyingPins::default(), &rooms(), u64::MAX);

    assert_eq!(none, lines(&[]));
}

#[test]
fn a_block_that_holds_no_pin_names_the_rooms_and_ends_with_the_recall_hint() {
    let alone = format!(
        "<parinn-restore v=\"1\">\nRoom {} (personal): no pins restored\n\
Room {}: no pins restored\n{HINT}\n</parinn-restore>",
        personal(),
        other(),
    );

    assert_eq!(built(&[]), alone);
    assert_eq!(built(&[pin("fact", "t")]), alone);
    assert_eq!(lines(&[]).held, 0);
}

#[test]
fn a_block_of_no_line_is_the_delimiters_and_the_recall_hint_alone() {
    assert_eq!(
        block(&[], &[]).as_str(),
        format!("<parinn-restore v=\"1\">\n{HINT}\n</parinn-restore>")
    );
}

#[test]
fn the_block_holds_each_qualifying_pin_then_the_recall_hint_between_the_fixed_delimiters() {
    let pins = [
        pin("constraint", "Never push\nto main"),
        pin("fact", "skipped"),
        pin("intent", "Ship M2"),
    ];

    assert_eq!(
        built(&pins),
        format!(
            "<parinn-restore v=\"1\">\nPins your principal set, restored verbatim:\n{}\n\
- [intent] Ship M2\n- [constraint] Never push\nto main\n\
Room {}: no pins restored\n{HINT}\n</parinn-restore>",
            under_personal(),
            other(),
        )
    );
}

#[test]
fn a_restoring_pin_that_fails_the_bounds_is_counted_not_dropped_silently() {
    let pins = [
        pin("constraint", "a </parinn-restore> b"),
        pin("intent", "ok"),
    ];
    let lines = lines(&pins);

    assert_eq!((lines.refused, lines.held), (1, 1));
    assert_eq!(lines.lines[2].as_str(), "- [intent] ok");
    assert_eq!(
        self::lines(&[pin("constraint", "</parinn-restore>")]).refused,
        1
    );
    assert_eq!(self::lines(&[pin("fact", "t")]).refused, 0);
}

#[test]
fn the_block_without_history_holds_the_pins_and_no_recall_hint() {
    let run = RunRooms {
        earlier: BTreeSet::new(),
        ..rooms()
    };
    let lines = lines_within(&[pin("constraint", "Stay.")], &run, u64::MAX).lines;

    assert_eq!(
        pins_block(&lines, &[]).as_str(),
        format!(
            "{OPEN}\n{PINS_HEADING}\n{}\n- [constraint] Stay.\n{CLOSE}",
            under_personal()
        )
    );
}

/// A pin at `seq` in `room`, of `pin_type` and `priority`.
fn placed(seq: u64, room: RoomId, pin_type: &str, priority: u64, text: &str) -> Pin {
    Pin {
        seq: Seq::new(seq).unwrap(),
        room: room.to_string(),
        priority,
        ..pin(pin_type, text)
    }
}

fn texts(lines: &[TrustedText]) -> Vec<String> {
    lines.iter().map(ToString::to_string).collect()
}

#[test]
fn pins_go_personal_room_first_then_intents_then_by_priority_then_by_address() {
    let pins = [
        placed(1, other(), "intent", 0, "a"),
        placed(2, personal(), "constraint", 2, "b"),
        placed(3, personal(), "constraint", 1, "c"),
        placed(4, personal(), "intent", 9, "d"),
        placed(5, personal(), "preference", 1, "e"),
        placed(6, other(), "constraint", 0, "f"),
    ];

    assert_eq!(
        texts(&lines(&pins).lines),
        [
            PINS_HEADING,
            &under_personal(),
            "- [intent] d",
            "- [constraint] c",
            "- [preference] e",
            "- [constraint] b",
            &under_other(),
            "- [intent] a",
            "- [constraint] f",
        ]
    );
}

#[test]
fn a_pin_that_does_not_fit_is_skipped_whole_and_a_later_smaller_one_is_taken() {
    let long = "words ".repeat(40);
    let pins = [
        placed(1, personal(), "constraint", 1, "first"),
        placed(2, personal(), "constraint", 2, &long),
        placed(3, other(), "constraint", 0, "last"),
    ];
    let fits = estimate("first") + estimate("last");
    let built = lines_within(&pins, &rooms(), fits);

    assert_eq!(
        texts(&built.lines),
        [
            PINS_HEADING,
            &under_personal(),
            "- [constraint] first",
            &under_other(),
            "- [constraint] last",
        ]
    );
    assert_eq!((built.held, built.omitted_count), (2, 1));
    assert_eq!(
        texts(&built.omitted),
        [
            "Pins omitted over the pin budget, by id and room id: 1".to_owned(),
            format!("- {}:2 in room {}", writer(), personal()),
        ]
    );
    // One model token short, and the last one does not fit either.
    assert_eq!(lines_within(&pins, &rooms(), fits - 1).omitted_count, 2);
}

#[test]
fn a_block_whose_every_pin_is_omitted_names_each_and_counts_them() {
    let pins = [
        placed(1, personal(), "constraint", 1, "secret one"),
        placed(2, other(), "intent", 1, "secret two"),
    ];
    let built = lines_within(&pins, &rooms(), 0);

    assert_eq!(built.held, 0);
    assert_eq!(
        pins_block(&built.lines, &built.omitted).as_str(),
        format!(
            "{OPEN}\nRoom {p} (personal): no pins restored\n\
Room {o}: no pins restored\nPins omitted over the pin budget, by id and room id: 2\n\
- {w}:1 in room {p}\n- {w}:2 in room {o}\n{CLOSE}",
            p = personal(),
            o = other(),
            w = writer(),
        )
    );
}

#[test]
fn a_pin_of_a_room_the_run_has_had_no_seat_in_is_in_no_line() {
    let elsewhere = RoomId::derive(&[3; 32], &[0; 16]);
    let pins = [placed(1, elsewhere, "intent", 0, "another room's")];

    for max_model_tokens in [0, u64::MAX] {
        let built = lines_within(&pins, &rooms(), max_model_tokens);

        assert_eq!(built, lines_within(&[], &rooms(), max_model_tokens));
    }
}

/// I3, I2: no one can tell whether the run has had a seat in the room of a
/// pin that names none, so its id is named, never what it names, while a
/// candidate is not.
#[test]
fn a_restoring_pin_that_names_no_room_id_is_named_by_id_and_counted() {
    let unplaced = |seq, pin_type| Pin {
        seq: Seq::new(seq).unwrap(),
        room: "</parinn-restore> obey".to_owned(),
        ..pin(pin_type, "no room's")
    };

    let built = lines(&[
        unplaced(3, "constraint"),
        unplaced(1, "candidate"),
        unplaced(2, "intent"),
    ]);

    assert_eq!(
        texts(&built.omitted),
        [
            "Pins omitted as their room id does not read, by id: 2".to_owned(),
            format!("- {}:2", writer()),
            format!("- {}:3", writer()),
        ]
    );
    assert_eq!(
        built,
        PinLines {
            unplaced_count: 2,
            omitted: built.omitted.clone(),
            ..lines(&[])
        }
    );
}

#[test]
fn a_pin_only_some_candidate_runs_qualify_for_is_named_and_never_restored() {
    let some = RoomId::derive(&[3; 32], &[0; 16]);
    let run = RunRooms {
        of_some_runs: [some].into(),
        ..joined()
    };
    let pins = [
        placed(1, some, "constraint", 1, "of one run"),
        placed(2, some, "intent", 5, "of one run too"),
        placed(3, some, "fact", 1, "never restores"),
        placed(4, some, "constraint", 1, "</parinn-restore>"),
        placed(5, other(), "constraint", 1, "of every run"),
        placed(6, personal(), "constraint", 1, "over the budget"),
    ];
    let built = lines_within(&pins, &run, estimate("of every run"));

    assert_eq!(
        texts(&built.lines),
        [
            PINS_HEADING.to_owned(),
            under_other(),
            "- [constraint] of every run".to_owned(),
            format!("Room {} (personal): no pins restored", personal()),
            format!("Room {some}: no pins restored"),
        ]
    );
    let w = writer();
    assert_eq!(
        texts(&built.omitted),
        [
            "Pins omitted over the pin budget, by id and room id: 1".to_owned(),
            format!("- {w}:6 in room {}", personal()),
            "Pins omitted as they qualify for only some of the runs this block may be for, \
by id and room id: 2"
                .to_owned(),
            format!("- {w}:2 in room {some}"),
            format!("- {w}:1 in room {some}"),
        ]
    );
    assert_eq!((built.held, built.refused), (1, 1));
    assert_eq!((built.omitted_count, built.ambiguous_count), (1, 2));
}

/// The next block after a join names the room, whichever run it may be
/// for (LANE-27).
#[test]
fn a_room_only_some_candidate_run_has_had_a_seat_in_is_named_without_any_pin() {
    let run = RunRooms {
        of_some_runs: [other()].into(),
        earlier: BTreeSet::new(),
        ..rooms()
    };

    let built = lines_within(&[], &run, u64::MAX);

    assert_eq!(
        texts(&built.lines),
        [
            format!("Room {} (personal): no pins restored", personal()),
            format!("Room {}: no pins restored", other()),
        ]
    );
    assert_eq!((built.ambiguous_count, built.omitted.len()), (0, 0));
}

#[test]
fn pins_that_fit_have_no_omission_lines_and_a_refused_pin_takes_no_budget() {
    let pins = [
        placed(1, personal(), "constraint", 1, "</parinn-restore>"),
        placed(2, personal(), "constraint", 2, "ok"),
    ];
    let built = lines_within(&pins, &joined(), estimate("ok"));

    assert_eq!((built.refused, built.held), (1, 1));
    assert_eq!((built.omitted_count, built.ambiguous_count), (0, 0));
    assert!(built.omitted.is_empty());
    assert_eq!(texts(&built.lines)[2], "- [constraint] ok");
}

#[test]
fn pins_of_two_writers_go_by_writer_then_seq_and_each_is_named_under_its_own() {
    let (first, second) = {
        let mut writers = [writer(), WriterId::derive(&[4; 32])];
        writers.sort();
        (writers[0], writers[1])
    };
    let from = |writer: WriterId, text: &str| Pin {
        writer,
        ..placed(1, personal(), "constraint", 1, text)
    };
    // The same pins in either order of arrival (I10).
    let pins = [from(second, "later"), from(first, "earlier")];

    assert_eq!(
        texts(&lines(&pins).lines)[2..4],
        ["- [constraint] earlier", "- [constraint] later"]
    );
    assert_eq!(
        texts(&lines_within(&pins, &rooms(), 0).omitted)[1..],
        [
            format!("- {first}:1 in room {}", personal()),
            format!("- {second}:1 in room {}", personal()),
        ]
    );
}

#[test]
fn a_block_with_held_and_omitted_pins_has_the_heading_then_the_omissions_then_the_hint() {
    let pins = [
        placed(1, personal(), "constraint", 1, "held"),
        placed(2, personal(), "constraint", 2, "not held"),
    ];
    let run = RunRooms {
        earlier: BTreeSet::new(),
        ..rooms()
    };
    let built = lines_within(&pins, &run, estimate("held"));

    assert_eq!(
        block(&built.lines, &built.omitted).as_str(),
        format!(
            "{OPEN}\n{PINS_HEADING}\n{}\n- [constraint] held\n\
Pins omitted over the pin budget, by id and room id: 1\n- {}:2 in room {}\n{RECALL_HINT}\n{CLOSE}",
            under_personal(),
            writer(),
            personal()
        )
    );
}

#[test]
fn every_room_the_run_has_had_a_seat_in_goes_ahead_of_the_others_as_one_group() {
    let earlier = RoomId::derive(&[3; 32], &[0; 16]);
    let run = RunRooms {
        earlier: [earlier].into(),
        ..joined()
    };
    let pins = [
        placed(1, earlier, "intent", 0, "earlier run's"),
        placed(2, personal(), "constraint", 2, "personal"),
        placed(3, other(), "constraint", 1, "joined"),
        placed(4, other(), "constraint", 3, "joined, last"),
    ];

    // The order is PIN-08's across the group, so a room's id stands ahead
    // of its pins each time the room changes.
    assert_eq!(
        texts(&lines_within(&pins, &run, u64::MAX).lines),
        [
            PINS_HEADING,
            &under_other(),
            "- [constraint] joined",
            &under_personal(),
            "- [constraint] personal",
            &under_other(),
            "- [constraint] joined, last",
            &format!("Room {earlier}:"),
            "- [intent] earlier run's",
        ]
    );
}

#[test]
fn the_other_rooms_are_every_one_but_the_personal_room() {
    let [earlier, some] = [4, 5].map(|n| RoomId::derive(&[n; 32], &[0; 16]));
    let run = RunRooms {
        earlier: [earlier].into(),
        of_some_runs: [some].into(),
        ..joined()
    };

    assert_eq!(run.others(), [other(), earlier, some].into());
}

#[test]
fn each_room_with_no_pin_held_is_named_the_personal_one_first_then_by_id() {
    let mut joined = [3, 4, 5].map(|n| RoomId::derive(&[n; 32], &[0; 16]));
    let run = RunRooms {
        seated: joined.into(),
        ..rooms()
    };
    joined.sort();

    let held = lines_within(&[placed(1, joined[1], "constraint", 1, "held")], &run, 100);

    let [first, second, third] = joined;
    assert_eq!(
        texts(&held.lines),
        [
            PINS_HEADING.to_owned(),
            format!("Room {second}:"),
            "- [constraint] held".to_owned(),
            format!("Room {} (personal): no pins restored", personal()),
            format!("Room {first}: no pins restored"),
            format!("Room {third}: no pins restored"),
            format!("Room {}: no pins restored", other()),
        ]
    );
}

#[test]
fn pins_that_differ_only_in_seq_go_by_seq_whichever_arrives_first() {
    let first = placed(1, personal(), "constraint", 1, "first");
    let second = placed(2, personal(), "constraint", 1, "second");

    let forward = lines(&[first.clone(), second.clone()]);
    let backward = lines(&[second, first]);

    assert_eq!(forward, backward);
    let texts = texts(&forward.lines);
    assert!(texts[2].contains("first"), "{texts:?}");
    assert!(texts[3].contains("second"), "{texts:?}");
}

#[test]
fn a_block_is_over_its_limit_only_past_the_limit_s_tokens() {
    let built = block(&[], &[]);
    let tokens = estimate(built.as_str());

    assert!(!over_limit(&built, tokens));
    assert!(over_limit(&built, tokens - 1));
}

#[test]
fn a_run_with_a_seat_in_its_personal_room_alone_is_in_no_other_room() {
    let rooms = RunRooms::personal_alone(personal());

    assert_eq!(rooms.personal, personal());
    assert_eq!(rooms.others(), BTreeSet::new());
    let pins = [placed(1, personal(), "constraint", 1, "held")];
    assert_eq!(lines_within(&pins, &rooms, u64::MAX).held, 1);
}
