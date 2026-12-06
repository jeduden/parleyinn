use administration::pin::Pin;
use record::id::Seq;

use super::*;

fn args(list: &[&str]) -> impl Iterator<Item = String> {
    list.iter()
        .map(|s| (*s).to_owned())
        .collect::<Vec<_>>()
        .into_iter()
}

fn pin(pin_type: &str) -> Pin {
    Pin {
        seq: Seq::new(4).unwrap(),
        room: "r".to_owned(),
        pin_type: pin_type.to_owned(),
        priority: 2,
        text: "Never push to main".to_owned(),
    }
}

#[test]
fn add_takes_the_text_with_defaults() {
    let add = parse_add(args(&["Never push to main"])).unwrap();

    assert_eq!(add.text, "Never push to main");
    assert_eq!(add.pin_type, "constraint");
    assert_eq!(add.priority, 1);
    assert_eq!(add.room, None);
}

#[test]
fn add_takes_its_flags_before_or_after_the_text() {
    let add = parse_add(args(&[
        "--room",
        "L1",
        "t",
        "--type",
        "fact",
        "--priority",
        "3",
    ]))
    .unwrap();

    assert_eq!(add.room.as_deref(), Some("L1"));
    assert_eq!(add.pin_type, "fact");
    assert_eq!(add.priority, 3);
}

#[test]
fn add_refuses_what_it_cannot_read() {
    for bad in [
        &[][..],
        &["a", "b"],
        &["t", "--type", "note"],
        &["t", "--type"],
        &["t", "--priority", "x"],
        &["t", "--priority"],
        &["t", "--room"],
        &["t", "--nope"],
    ] {
        assert!(parse_add(args(bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn a_listing_names_each_pin_and_whether_it_qualifies() {
    let mut out = Vec::new();
    write_pins(&[pin("constraint"), pin("fact")], false, &mut out).unwrap();
    let shown = String::from_utf8(out).unwrap();

    assert!(shown.contains("constraint 2 qualifying: Never push to main"));
    assert!(shown.contains("fact 2 not restoring: Never push to main"));
}

#[test]
fn a_json_listing_is_one_array() {
    let mut out = Vec::new();
    write_pins(&[pin("constraint")], true, &mut out).unwrap();
    let shown: serde_json::Value = serde_json::from_slice(&out).unwrap();

    assert_eq!(shown[0]["text"], "Never push to main");
    assert_eq!(shown[0]["qualifying"], true);
}
