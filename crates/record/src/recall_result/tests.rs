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
    let rendered = format!("{{\"{MARK}\":1,\"items\":{items}}}");
    let once = json!({"text": rendered}).to_string();
    let twice = json!({"line": once}).to_string();
    for text in [&rendered, &once, &twice] {
        assert_eq!(addresses(text), [first, second], "{text}");
    }
    let cut = &rendered[..rendered.find("\"content\"").unwrap()];
    assert_eq!(addresses(&format!("{cut} [truncated]")), [first]);
}

#[test]
fn an_address_no_recall_result_item_holds_is_not_read() {
    let (_, full) = full(3);
    for text in [
        format!("{MARK} \"range\":\"{full}\""),
        format!("see {full} {MARK}"),
        format!("\"address\":\"{full}\""),
        format!("{MARK} \"address\":\"parinn:room/x/w/y/z\""),
    ] {
        assert_eq!(addresses(&text), [], "{text}");
    }
}
