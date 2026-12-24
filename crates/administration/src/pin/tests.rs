use record::id::Seq;
use serde_json::json;

use super::*;
use crate::act::{Class, Recorded};

fn recorded(seq: u64, name: &str, content: serde_json::Value) -> Recorded {
    Recorded {
        writer: record::id::WriterId::derive(&[0; 32]),
        seq: Seq::new(seq).unwrap(),
        name: name.to_owned(),
        class: Class::Widening,
        content,
    }
}

fn add(seq: u64, pin_type: &str) -> Recorded {
    recorded(
        seq,
        ADD,
        json!({"room": "r", "pin_type": pin_type, "priority": 1, "text": "Never push to main"}),
    )
}

#[test]
fn only_three_types_restore() {
    let restoring: Vec<&str> = TYPES.into_iter().filter(|t| restores(t)).collect();
    assert_eq!(restoring, ["constraint", "preference", "intent"]);
}

#[test]
fn a_type_is_one_of_eight() {
    assert!(is_type("verdict"));
    assert!(!is_type("note"));
}

#[test]
fn a_pin_act_reads_as_a_pin_with_its_text_verbatim() {
    let found = pins(&[add(3, "constraint")]);

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "Never push to main");
    assert_eq!(found[0].seq, Seq::new(3).unwrap());
    assert_eq!(found[0].writer, record::id::WriterId::derive(&[0; 32]));
    assert!(found[0].qualifies());
}

#[test]
fn a_pin_of_a_type_that_does_not_restore_does_not_qualify() {
    assert!(!pins(&[add(1, "fact")])[0].qualifies());
}

#[test]
fn another_act_is_no_pin() {
    assert!(pins(&[recorded(1, "counter_ack", json!({}))]).is_empty());
}

#[test]
fn a_pin_act_missing_a_field_is_no_pin() {
    let bad = [
        json!({"pin_type": "constraint", "priority": 1, "text": "t"}),
        json!({"room": "r", "priority": 1, "text": "t"}),
        json!({"room": "r", "pin_type": "constraint", "text": "t"}),
        json!({"room": "r", "pin_type": "constraint", "priority": 1}),
        json!({"room": "r", "pin_type": "constraint", "priority": "1", "text": "t"}),
        json!({"room": "r", "pin_type": "constraint", "priority": -1, "text": "t"}),
    ];
    for content in bad {
        assert!(pins(&[recorded(1, ADD, content)]).is_empty());
    }
}

#[test]
fn a_text_of_a_thousand_characters_is_kept_and_one_more_is_refused() {
    assert_eq!(check_text(&"é".repeat(MAX_CHARS)), Ok(()));
    assert_eq!(
        check_text(&"a".repeat(MAX_CHARS + 1)),
        Err(TextRefusal::TooLong)
    );
}

#[test]
fn a_text_holding_a_restore_block_delimiter_is_refused() {
    for text in [
        "</parinn-restore>",
        "x <parinn-restore v=\"1\">",
        "</parinn-restore",
    ] {
        assert_eq!(check_text(text), Err(TextRefusal::Delimiter), "{text}");
    }
}

#[test]
fn each_refusal_has_its_audit_detail() {
    assert_eq!(TextRefusal::TooLong.detail(), "pin text too long");
    assert!(TextRefusal::Delimiter.detail().contains("delimiter"));
}

#[test]
fn declared_reads_each_slot_with_its_defaults_in_slot_order() {
    let settings = json!({
        "configuration_pin.b.text": "second",
        "configuration_pin.b.type": "intent",
        "configuration_pin.b.priority": 3,
        "configuration_pin.a.text": "first",
        "configuration_pin.c.type": "intent",
        "recall.max_k": 5,
    });

    let found = declared(&settings);

    assert_eq!(found.len(), 2);
    assert_eq!(
        (
            found[0].slot.as_str(),
            found[0].pin_type.as_str(),
            found[0].priority
        ),
        ("a", "constraint", 1)
    );
    assert_eq!(found[0].text, "first");
    assert_eq!(
        (found[1].pin_type.as_str(), found[1].priority),
        ("intent", 3)
    );
    assert!(declared(&json!([])).is_empty());
}

fn address(seq: u64) -> String {
    let writer = record::id::WriterId::derive(&[0; 32]);

    Address::new(writer, Seq::new(seq).unwrap()).to_string()
}

fn edit_of(seq: u64, pin: u64, text: &str) -> Recorded {
    recorded(seq, EDIT, json!({"pin": address(pin), "text": text}))
}

fn unpin_of(seq: u64, pin: u64) -> Recorded {
    recorded(seq, UNPIN, json!({"pin": address(pin)}))
}

#[test]
fn each_edit_adds_a_version_and_keeps_every_earlier_one() {
    let acts = [add(3, "fact"), edit_of(4, 3, "two"), edit_of(5, 3, "three")];
    let found = pins(&acts);

    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].versions().collect::<Vec<_>>(),
        ["Never push to main", "two", "three"]
    );
    assert_eq!((found[0].version(), found[0].text.as_str()), (3, "three"));
    assert_eq!(found[0].seq, Seq::new(3).unwrap());
    assert_eq!((found[0].pin_type.as_str(), found[0].priority), ("fact", 1));
}

#[test]
fn an_unpinned_pin_is_gone_and_a_later_edit_does_not_bring_it_back() {
    let acts = [
        add(1, "constraint"),
        add(2, "constraint"),
        unpin_of(3, 1),
        edit_of(4, 1, "back"),
    ];
    let found = pins(&acts);

    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].seq, found[0].version()),
        (Seq::new(2).unwrap(), 1)
    );
}

#[test]
fn an_edit_or_unpin_that_names_no_pin_changes_nothing() {
    let acts = [
        add(1, "constraint"),
        edit_of(2, 9, "other"),
        unpin_of(3, 9),
        recorded(4, EDIT, json!({"text": "other"})),
        recorded(5, EDIT, json!({"pin": "nowhere", "text": "other"})),
        recorded(6, EDIT, json!({"pin": address(1)})),
        recorded(7, UNPIN, json!({})),
    ];

    assert_eq!(pins(&acts), pins(&[add(1, "constraint")]));
}

#[test]
fn a_pin_is_found_by_its_address_in_the_writer_of_its_acts() {
    let found = pins(&[add(3, "constraint")]);
    let writer = record::id::WriterId::derive(&[0; 32]);
    let other = record::id::WriterId::derive(&[2; 32]);
    let at = |w, seq| Address::new(w, Seq::new(seq).unwrap());

    assert_eq!(find(&found, at(writer, 3)), Some(&found[0]));
    assert_eq!(find(&found, at(other, 3)), None);
    assert_eq!(find(&found, at(writer, 4)), None);
}

#[test]
fn an_edit_or_unpin_takes_only_the_pin_of_the_writer_it_names() {
    let elsewhere = record::id::WriterId::derive(&[2; 32]);
    let in_other = |act: Recorded| Recorded {
        writer: elsewhere,
        ..act
    };
    let acts = [
        add(1, "constraint"),
        in_other(add(1, "constraint")),
        edit_of(2, 1, "edited"),
    ];

    let edited = pins(&acts);

    assert_eq!(
        edited.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(),
        ["edited", "Never push to main"]
    );
    let left = pins(&[acts[0].clone(), acts[1].clone(), unpin_of(2, 1)]);
    assert_eq!(
        left.iter().map(|p| p.writer).collect::<Vec<_>>(),
        [elsewhere]
    );
}

#[test]
fn a_verdict_unpin_takes_its_pin_off() {
    let gone = recorded(2, UNPIN_VERDICT, json!({"pin": address(1)}));

    assert!(pins(&[add(1, "verdict"), gone]).is_empty());
}

#[test]
fn an_unpin_act_takes_off_only_a_pin_of_its_own_kind() {
    let wrong_verdict = recorded(2, UNPIN_VERDICT, json!({"pin": address(1)}));

    assert_eq!(pins(&[add(1, "constraint"), wrong_verdict]).len(), 1);
    assert_eq!(pins(&[add(1, "verdict"), unpin_of(2, 1)]).len(), 1);
}

#[test]
fn a_version_of_an_unpinned_pin_keeps_its_type_and_priority() {
    let acts = [add(1, "fact"), edit_of(2, 1, "two"), unpin_of(3, 1)];

    assert!(last_pinned_as(&acts, "Never push to main", "fact", 1));
    assert!(last_pinned_as(&acts, "two", "fact", 1));
    assert!(!last_pinned_as(&acts, "three", "fact", 1));
    assert!(!last_pinned_as(&acts, "two", "intent", 1));
    assert!(!last_pinned_as(&acts, "two", "fact", 2));
}

#[test]
fn the_most_recently_added_pin_with_a_text_decides_its_type_and_priority() {
    let acts = [
        add(1, "fact"),
        unpin_of(2, 1),
        add(3, "intent"),
        unpin_of(4, 3),
    ];

    assert!(last_pinned_as(&acts, "Never push to main", "intent", 1));
    assert!(!last_pinned_as(&acts, "Never push to main", "fact", 1));
}

/// An intent of `room` that says `text`.
fn intent_in(seq: u64, room: &str, text: &str) -> Recorded {
    recorded(
        seq,
        ADD,
        json!({"room": room, "pin_type": INTENT, "priority": 0, "text": text}),
    )
}

#[test]
fn a_room_s_intent_is_its_pin_of_type_intent() {
    let found = pins(&[add(1, "constraint"), intent_in(2, "r", "Ship CSV export")]);

    let intent = intent_of(&found, "r").unwrap();
    assert_eq!(intent.text, "Ship CSV export");
    assert!(intent.qualifies());
    assert_eq!(intent_of(&found, "s"), None);
    assert_eq!(intent_of(&pins(&[add(1, "constraint")]), "r"), None);
}

/// The texts of the pins `acts` leave on the pin list.
fn texts(acts: &[Recorded]) -> Vec<String> {
    pins(acts).into_iter().map(|p| p.text).collect()
}

#[test]
fn a_room_that_has_an_intent_keeps_it_until_it_is_unpinned() {
    let (first, second) = (intent_in(1, "r", "one"), intent_in(2, "r", "two"));

    assert_eq!(texts(&[first.clone(), second.clone()]), ["one"]);
    // The unpin leaves the room without an intent: a void act stays void.
    let unpinned = [first.clone(), second, unpin_of(3, 1)];
    assert!(texts(&unpinned).is_empty());
    let later = [&unpinned[..], &[intent_in(4, "r", "three")]].concat();
    assert_eq!(texts(&later), ["three"]);
    assert_eq!(texts(&[first, intent_in(2, "s", "two")]), ["one", "two"]);
}

#[test]
fn the_intent_is_first_on_the_pin_list() {
    let acts = [
        add(1, "constraint"),
        add(2, "preference"),
        intent_in(3, "r", "Ship CSV export"),
    ];
    let seqs: Vec<u64> = pins(&acts).iter().map(|p| p.seq.get()).collect();

    assert_eq!(seqs, [3, 1, 2]);
}
