use serde_json::json;

use super::*;
use crate::id::{RoomId, Seq, WriterId};

/// The full address of event `seq` of one writer in one room.
fn full(seq: u64) -> (Address, String) {
    let room = RoomId::derive(&[2; 32], &[3; 16]);
    let address = Address::new(WriterId::derive(&[1; 32]), Seq::new(seq).unwrap());

    (address, address.full(&room))
}

#[test]
fn the_addresses_a_recall_result_names_are_read_at_any_escaping_and_from_one_cut_short() {
    let ((first, a), (second, b)) = (full(12), full(7));
    let items = json!([{"address": a, "content": "x"}, {"address": b, "content": "y"}]);
    let rendered = format!("{{\"{ENVELOPE_KEY}\":1,\"items\":{items}}}");
    let once = json!({"text": rendered}).to_string();
    let twice = json!({"line": once}).to_string();
    let spaced = rendered.replace("\":\"", "\" : \"");
    for text in [&rendered, &once, &twice, &spaced] {
        assert_eq!(addresses(text), [first, second], "{text}");
    }
    let cut = &rendered[..rendered.find("\"content\"").unwrap()];
    assert_eq!(addresses(&format!("{cut} [truncated]")), [first]);
}

/// A result cut inside an address names no event: the digits left of its
/// seq would name another one.
#[test]
fn an_address_cut_short_names_no_event() {
    let (_, whole) = full(123);
    let item =
        |address: &str| format!("{{\"{ENVELOPE_KEY}\":1,\"items\":[{{\"address\":\"{address}");
    let cut = &whole[..whole.len() - 1];

    for text in [
        item(cut),
        item(&whole),
        format!("{} [truncated]\"", item(cut)),
        json!({ "text": item(cut) }).to_string(),
    ] {
        assert_eq!(addresses(&text), [], "{text}");
    }
}

#[test]
fn an_address_no_recall_result_item_holds_is_not_read() {
    let (_, full) = full(3);
    for text in [
        format!("{ENVELOPE_KEY} \"range\":\"{full}\""),
        format!("see {full} {ENVELOPE_KEY}"),
        format!("{ENVELOPE_KEY} the purged address: {full}"),
        format!("{ENVELOPE_KEY} the purged address: \"{full}\""),
        format!("{ENVELOPE_KEY} \"address: {full}\""),
        format!("{ENVELOPE_KEY} \"old_address\":\"{full}\""),
        format!("{ENVELOPE_KEY} \\\"address\":\"{full}\""),
        format!("{ENVELOPE_KEY} \"address\":\\\"{full}\\\""),
        format!("\"address\":\"{full}\""),
        format!("{ENVELOPE_KEY} \"address\":\"parinn:room/x/w/y/z\""),
    ] {
        assert_eq!(addresses(&text), [], "{text}");
    }
}

/// Read past each beginning of an address to the end of the text, these
/// would take minutes.
#[test]
fn a_text_that_repeats_the_beginning_of_an_address_is_read_once() {
    for beginning in ["\"address\":\"parinn:room/", "addressparinn:room/"] {
        let text = format!("{ENVELOPE_KEY} {}\"", beginning.repeat(100_000));

        assert_eq!(addresses(&text), []);
    }
}
