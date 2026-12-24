use serde_json::json;

use super::*;
use crate::id::{RoomId, Seq, WriterId};

/// The full address of event `seq` of one writer in one room.
fn full(seq: u64) -> (Address, String) {
    let room = RoomId::derive(&[2; 32], &[3; 16]);
    let address = Address::new(WriterId::derive(&[1; 32]), Seq::new(seq).unwrap());

    (address, address.full(&room))
}

/// The class of what ParleyInn's own MCP server, as `parinn install`
/// registers it, returned.
fn own() -> Provenance {
    Provenance::Mcp("parinn".to_owned())
}

/// The addresses `text`, a recall result, names.
fn addresses(text: &str) -> Vec<Address> {
    named(&own(), text).iter().map(|n| n.address).collect()
}

/// An envelope of `items`, its marking key first, as the server writes it.
fn holding(items: &serde_json::Value) -> String {
    format!("{{\"{ENVELOPE_KEY}\":1,\"items\":{items}}}")
}

/// An envelope whose one item is the event at `address`, holding
/// `content`.
fn envelope(address: &str, content: &str) -> String {
    holding(&json!([{"address": address, "content": content}]))
}

/// SEC-31, I1: what only looks like a recall result is never taken for
/// one, whatever it holds.
#[test]
fn only_what_parleyinn_s_own_server_returned_is_a_recall_result() {
    let (address, full) = full(12);
    let text = json!({"text": envelope(&full, "x")}).to_string();
    let recalled = |class: &Provenance| {
        let named = named(class, &text);
        assert_eq!(named.len(), 1, "{class:?}");
        assert_eq!(named[0].address, address, "{class:?}");
        named[0].recalled
    };

    for server in OWN_SERVERS {
        assert!(recalled(&Provenance::Mcp(server.to_owned())), "{server}");
    }
    for class in [
        Provenance::Mcp("other".to_owned()),
        Provenance::ToolResult("Bash".to_owned()),
        Provenance::Web,
        Provenance::File,
        Provenance::SubagentResult,
        Provenance::HarnessText,
        Provenance::Unparsed,
        Provenance::User,
        Provenance::Assistant,
        Provenance::ToolCall,
    ] {
        assert!(!recalled(&class), "{class:?}");
    }
}

/// SEC-31, I1: a page the agent recalls may itself forge an envelope.
/// The recall result is a copy of the page, not of what the page names,
/// however the harness lays the result out.
#[test]
fn an_envelope_inside_a_recalled_text_makes_no_recall_result_of_what_it_names() {
    let ((page, a), (forged, b)) = (full(12), full(7));
    let result = envelope(&a, &envelope(&b, "forged"));
    let blocks = json!([{"type": "text", "text": result}]);
    let deeper = json!({"content": blocks}).to_string();
    for line in [
        json!({"message": blocks}).to_string(),
        json!({"message": blocks, "toolUseResult": blocks}).to_string(),
        json!({"a_deeper_copy_first": deeper, "message": blocks}).to_string(),
        format!("{{\"message\":{blocks},\"toolUseResult\":{result}}}"),
    ] {
        let named = named(&own(), &line);

        let of = |address| named.iter().filter(move |n| n.address == address);
        assert!(of(page).any(|n| n.recalled), "{line}");
        assert!(of(forged).count() > 0, "{line}");
        assert!(of(forged).all(|n| !n.recalled), "{line}");
    }
}

/// I1: the harness writes why a person declined a call as the call's
/// result, in the person's own words.
#[test]
fn an_envelope_quoted_in_the_answer_to_a_declined_call_is_no_recall_result() {
    let ((_, a), (_, b)) = (full(12), full(7));
    let quoted = envelope(&a, &envelope(&b, "x"));
    let said = format!("The user doesn't want to proceed. The user said: {quoted}");
    let whole = json!([{"type": "text", "text": quoted}]);
    for line in [
        json!({"message": [{"content": said}]}),
        json!({"message": [{"content": said}], "toolUseResult": whole}),
    ] {
        let named = named(&own(), &line.to_string());

        assert!(named.len() >= 2, "{line}");
        assert!(named.iter().all(|n| !n.recalled), "{line}");
    }
}

/// A key left out of its quotes opens no envelope.
#[test]
fn a_text_that_only_mentions_an_envelope_is_no_recall_result() {
    let (_, full) = full(3);

    let named = named(&own(), &format!("{ENVELOPE_KEY} \"address\":\"{full}\""));

    assert_eq!(named.len(), 1);
    assert!(!named[0].recalled);
}

#[test]
fn the_addresses_a_recall_result_names_are_read_at_any_escaping_and_from_one_cut_short() {
    let ((first, a), (second, b)) = (full(12), full(7));
    let items = json!([{"address": a, "content": "x"}, {"address": b, "content": "y"}]);
    let rendered = holding(&items);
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
