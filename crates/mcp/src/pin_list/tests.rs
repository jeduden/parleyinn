use administration::act::{Act, Class};
use administration::quarantine::Selector;
use key::random::OsEntropy;
use key::signing::SeatKey;
use record::id::Seq;

use super::*;
use crate::tests::joined::{Joining, RUN};
use crate::{Note, RecallWriter};

/// A pin of `pin_type` in `room`, that says `text`.
fn pin_in(room: impl ToString, pin_type: &str, text: &str) -> Act {
    Act::PinAdd {
        room: room.to_string(),
        pin_type: pin_type.to_owned(),
        priority: 1,
        text: text.to_owned(),
    }
}

/// Pins `text` in the personal room as a `pin_type`.
fn pin(j: &mut Joining, pin_type: &str, text: &str) -> Address {
    let act = pin_in(j.node().personal_room, pin_type, text);

    j.act(j.device_writer(), &act)
}

/// Quarantines the event at `address`, as an act of `class`.
fn quarantine(j: &mut Joining, address: Address, class: Class) {
    let selector = Selector::Range {
        writer: address.writer,
        first: address.seq,
        last: address.seq,
    };
    let add = Act::QuarantineAdd {
        selector,
        reason: "suspect".to_owned(),
        class,
        seen: Vec::new(),
    };
    j.act(j.device_writer(), &add);
}

/// A server of `j`'s run that records candidates and recalls.
fn recording(j: &Joining, run: &str) -> Server {
    j.server(run).with_recall_writer(RecallWriter {
        writer: j.device_writer(),
        redact: Some(Box::new(|t| (t.to_owned(), Vec::new(), false))),
    })
}

/// What `pin_list` serves the run `run`.
fn listed(server: &mut Server, arguments: &Value, run: Option<&str>) -> Envelope {
    server.pin_list(arguments, run).unwrap().envelope
}

fn contents(envelope: &Envelope) -> Vec<&str> {
    envelope.items.iter().map(|i| i.content.as_str()).collect()
}

#[test]
fn a_run_is_served_its_personal_room_s_pins_that_restore_an_intent_first() {
    let mut j = Joining::new();
    let first = pin(&mut j, "constraint", "Never push to main");
    pin(&mut j, "fact", "The build takes a minute");
    pin(&mut j, "intent", "Ship CSV export");
    let personal = j.node().personal_room;

    let found = listed(&mut j.server(RUN), &json!({}), Some(RUN));

    assert_eq!(contents(&found), ["Ship CSV export", "Never push to main"]);
    let item = &found.items[1];
    assert_eq!(item.address, first.full(&personal));
    assert_eq!(item.provenance, "operator");
    assert_eq!(item.trust, envelope::TrustLevel::Trusted);
    assert_eq!(item.run, envelope::Run::Other);
}

#[test]
fn a_joined_room_s_pins_are_served_to_its_run_alone_whatever_scope_it_names() {
    let mut j = Joining::new();
    pin(&mut j, "constraint", "everywhere");
    let act = pin_in(j.room(), "constraint", "in the room");
    j.act(j.created.writer, &act);
    j.add_run("other");

    let before = listed(&mut j.server(RUN), &json!({}), Some(RUN));
    j.joined();

    assert_eq!(contents(&before), ["everywhere"]);
    for arguments in [
        json!({}),
        json!({"scope": "room"}),
        json!({"scope": "rooms"}),
    ] {
        let found = listed(&mut j.server(RUN), &arguments, Some(RUN));
        assert_eq!(
            contents(&found),
            ["everywhere", "in the room"],
            "{arguments}"
        );
    }
    let other = listed(&mut j.server("other"), &json!({}), Some("other"));
    assert_eq!(contents(&other), ["everywhere"]);
}

#[test]
fn a_call_that_names_a_room_lists_no_pin_yet() {
    let mut j = Joining::new();
    pin(&mut j, "constraint", "everywhere");
    let arguments = json!({"room": j.node().personal_room.to_string()});

    let found = listed(&mut j.server(RUN), &arguments, Some(RUN));

    assert_eq!(found, Envelope::default());
}

#[test]
fn an_edited_pin_is_served_at_its_newest_version_and_an_unpinned_one_not_at_all() {
    let mut j = Joining::new();
    let edited = pin(&mut j, "constraint", "before");
    let gone = pin(&mut j, "constraint", "gone");
    let edit = Act::PinEdit {
        pin: edited,
        text: "after".to_owned(),
    };
    let version = j.act(j.device_writer(), &edit);
    j.act(j.device_writer(), &Act::PinUnpin { pin: gone });
    let personal = j.node().personal_room;

    let found = listed(&mut j.server(RUN), &json!({}), Some(RUN));

    assert_eq!(contents(&found), ["after"]);
    assert_eq!(found.items[0].address, version.full(&personal));
}

/// I5: a cut quarantine leaves the pin in the restore block, and holds it
/// back here; a widening one takes it out of both.
#[test]
fn a_quarantined_pin_shows_as_a_marker_while_it_still_restores() {
    let mut j = Joining::new();
    let cut = pin(&mut j, "constraint", "still restores");
    let widening = pin(&mut j, "constraint", "restores no more");
    pin(&mut j, "constraint", "kept");
    quarantine(&mut j, cut, Class::Cut);
    quarantine(&mut j, widening, Class::Widening);
    let personal = j.node().personal_room;

    let found = listed(&mut j.server(RUN), &json!({}), Some(RUN));

    assert_eq!(contents(&found), ["kept"]);
    let range = cut.full(&personal);
    assert_eq!(found.quarantine_markers, [QuarantineMarker { range }]);
}

#[test]
fn a_run_s_own_candidates_follow_its_pins_marked_by_kind_and_untrusted() {
    let mut j = Joining::new();
    pin(&mut j, "constraint", "a pin");
    j.add_run("other");
    let mut server = recording(&j, RUN);
    for (text, run) in [
        ("mine", Some(RUN)),
        ("theirs", Some("other")),
        ("no one's", None),
    ] {
        let (said, refused) = server.pin_candidate_propose(&json!({"text": text}), run);
        assert!(!refused, "{said}");
    }

    let found = listed(&mut server, &json!({}), Some(RUN));
    let unbound = listed(&mut server, &json!({}), None);

    assert_eq!(contents(&found), ["a pin", "mine"]);
    let candidate = &found.items[1];
    assert_eq!(candidate.kind, "pin_candidate");
    assert_eq!(candidate.provenance, "assistant");
    assert_eq!(candidate.trust, envelope::TrustLevel::Untrusted);
    assert_eq!(contents(&unbound), ["a pin"]);
}

#[test]
fn a_wider_scope_is_noted_and_the_recall_event_names_each_pin_served() {
    let mut j = Joining::new();
    let served = pin(&mut j, "constraint", "a pin");
    let mut server = recording(&j, RUN);
    let personal = j.node().personal_room;
    let arguments = json!({"scope": "rooms"});

    let result = server.pin_list(&arguments, Some(RUN)).unwrap();
    server.record("pin_list", &arguments, Some(RUN), &result);

    let noted = Note::Extended {
        tool: "pin_list",
        scope: "rooms",
    };
    assert_eq!(server.take_notes(), [noted]);
    let log = j.store.log(j.device_writer()).unwrap();
    let recall = log.last().unwrap().content.as_ref().unwrap();
    assert_eq!(recall["returned"], json!([served.full(&personal)]));
}

/// The cause kept of a refused call that could not read the record.
#[track_caller]
fn cause(refused: Result<impl std::fmt::Debug, Refusal>) -> String {
    match refused.unwrap_err() {
        Refusal::Unread { cause, .. } => cause,
        Refusal::Text(text) => panic!("refused in fixed text: {text}"),
    }
}

/// I6: no pin of a node whose device seat the record lacks is a failed
/// read, never an empty list.
#[test]
fn a_record_without_this_node_s_device_seat_is_a_failed_read() {
    let j = Joining::new();
    let mut server = j.server(RUN);
    server.node.device_key = SeatKey::mint(&mut OsEntropy).unwrap().public();

    let refused = server.pin_list(&json!({}), Some(RUN));

    assert_eq!(cause(refused), NO_DEVICE_SEAT);
}

#[test]
fn an_address_the_record_has_no_event_at_is_a_failed_read() {
    let j = Joining::new();
    let address = Address::new(j.device_writer(), Seq::new(999).unwrap());

    let refused = j.server(RUN).stored_at(address);

    assert_eq!(cause(refused), format!("no event or no seat at {address}"));
}

/// RCL-03: pins and markers past the cap come with the cursor's next calls,
/// each once and in order, and no call's answer is over it.
#[test]
fn a_call_stops_at_its_cap_and_its_cursor_goes_on_to_the_rest() {
    let mut j = Joining::new();
    let texts: Vec<String> = (10..40)
        .map(|n| format!("{n}{}", "é".repeat(998)))
        .collect();
    let pins: Vec<Address> = texts.iter().map(|t| pin(&mut j, "constraint", t)).collect();
    let (held, shown) = pins.split_at(15);
    for address in held {
        quarantine(&mut j, *address, Class::Cut);
    }
    let personal = j.node().personal_room;
    let mut server = j.server(RUN);
    let (mut items, mut markers, mut calls) = (Vec::new(), Vec::new(), 0);
    let mut arguments = json!({});
    // Each call goes on by one at least, so more calls than pins is a loop.
    for _ in &pins {
        let found = listed(&mut server, &arguments, Some(RUN));
        calls += 1;
        assert!(tokens::estimate(&found.render()) <= CAP);
        items.extend(found.items.into_iter().map(|i| i.address));
        markers.extend(found.quarantine_markers.into_iter().map(|m| m.range));
        assert_eq!(found.truncated, found.next_cursor.is_some());
        let Some(next) = found.next_cursor else { break };
        assert_eq!(server.take_notes(), [Note::Truncated("pin_list")]);
        arguments = json!({"cursor": next});
    }

    let full = |of: &[Address]| -> Vec<String> { of.iter().map(|a| a.full(&personal)).collect() };
    assert!(calls > 1);
    assert_eq!(items, full(shown));
    assert_eq!(markers, full(held));
    assert!(server.take_notes().is_empty());
}

#[test]
fn many_quarantined_pins_stop_a_call_at_its_cap_too() {
    let mut j = Joining::new();
    for n in 0..120 {
        pin(&mut j, "constraint", &format!("pin {n}"));
    }
    let writer = j.device_writer();
    let add = Act::QuarantineAdd {
        selector: Selector::Writer(writer),
        reason: "suspect".to_owned(),
        class: Class::Cut,
        seen: Vec::new(),
    };
    j.act(writer, &add);

    let found = listed(&mut j.server(RUN), &json!({}), Some(RUN));

    assert!(found.truncated && found.items.is_empty());
    assert!(!found.quarantine_markers.is_empty());
    assert!(tokens::estimate(&found.render()) <= CAP);
}

#[test]
fn a_cursor_that_names_no_pin_of_the_run_is_refused() {
    let mut j = Joining::new();
    pin(&mut j, "constraint", "a pin");
    let mut server = j.server(RUN);
    let elsewhere = Cursor {
        writer: j.run.writer,
        seq: Seq::FIRST,
        offset: 0,
        to: Seq::FIRST,
    };
    for cursor in [json!(elsewhere.encode()), json!("zz"), json!(3)] {
        let refused = server.pin_list(&json!({"cursor": cursor}), Some(RUN));

        match refused.unwrap_err() {
            Refusal::Text(text) => assert_eq!(text, BAD_CURSOR),
            Refusal::Unread { cause, .. } => panic!("{cause}"),
        }
    }
}

#[test]
fn the_first_pin_goes_in_whatever_it_costs_and_the_next_only_if_it_fits() {
    let mut listing = Listing {
        left: 0,
        envelope: Envelope::default(),
    };

    assert!(listing.takes(5));
    let range = "A1·1".to_owned();
    listing
        .envelope
        .quarantine_markers
        .push(QuarantineMarker { range });
    assert!(!listing.takes(5));
    // Each costs itself and a comma: two of 5 leave 5 of 17, which holds 4.
    listing.left = 17;
    assert!(listing.takes(5) && listing.takes(5));
    assert!(!listing.takes(5));
    assert!(listing.takes(4));
}
