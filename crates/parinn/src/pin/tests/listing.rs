//! What `parinn pin list` says of a node's pins and pin candidates once
//! some of them are quarantined (PIN-10, SEC-12, VIEW-11).

use super::*;
use crate::tests::unread_acts::with_an_unread_act_of_a_replaced_seat;

/// The address of the act recorded right after the one at `address`.
fn next(address: &str) -> String {
    let (at, _) = Address::parse(address).unwrap();

    Address::new(at.writer, at.seq.next().unwrap()).to_string()
}

/// Quarantines the act at `address` in `p`, or releases it, as `verb`
/// says.
fn quarantine(p: &Process, verb: &str, address: &str) {
    let (code, _, err) = p.invoke(&["quarantine", verb, "--range", address], &DEV);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
}

/// Has an agent propose `text` as a pin through the MCP server of `p`, and
/// returns the pin candidate's address.
fn proposed(p: &Process, text: &str) -> String {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = store::Store::open(&home.store()).unwrap();
    let node = administration::node::Node::find(&home, &store).unwrap();
    let mut server = mcp::Server::new(store, "v", node.device().public(), node.personal_room())
        .with_recall_writer(mcp::RecallWriter {
            writer: node.device_writer(),
            redact: Some(Box::new(|t| (t.to_owned(), Vec::new(), false))),
        });
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params":
        {"name": "pin_candidate_propose", "arguments": {"text": text}}});
    let said = server.handle(&call.to_string()).unwrap();
    assert!(said.contains("\"isError\":false"), "{said}");
    let (_, shown, _) = p.invoke(&["pin", "list", "--json"], &DEV);
    let shown: serde_json::Value = serde_json::from_str(&shown).unwrap();

    shown["candidates"][0]["address"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// PIN-10: what is on the pin list and what restores are two questions.
#[test]
fn a_node_s_pins_are_its_pin_list_and_the_version_each_restores_by() {
    let p = Process::new();
    let pin = added(&p, "first");
    p.invoke(&["pin", "edit", &pin, "second"], &DEV);
    p.invoke(&["pin", "add", "--type", "fact", "a fact"], &DEV);
    p.invoke(&["quarantine", "add", "--range", &next(&pin)], &DEV);

    let pins = p
        .with_context(&DEV, |ctx| Pins::of(&Taking::open(ctx).unwrap()))
        .unwrap();

    let by = |p: &Pin| pins.restoring(p).map(|by| by.text.clone());
    let found: Vec<_> = pins.listed.iter().map(|p| (&*p.text, by(p))).collect();
    assert_eq!(
        found,
        [("second", Some("first".to_owned())), ("a fact", None)]
    );
}

/// PIN-10, VIEW-11: the listing names the version a pin restores by and
/// that its newest is quarantined, and shows no quarantined text.
#[test]
fn a_listing_names_the_version_a_pin_qualifies_by_and_shows_no_quarantined_text() {
    let p = Process::new();
    let at = added(&p, "one");
    p.invoke(&["pin", "edit", &at, "two"], &DEV);
    let shown = |standing: &str, by: Option<usize>, versions: [Option<&str>; 2]| {
        let (_, line, _) = p.invoke(&["pin", "list"], &DEV);
        assert_eq!(line, format!("{at} v2 constraint 1 {standing}\n"));
        let pin = &listed(&p)[0];
        assert_eq!(pin["qualifying"], by.is_some(), "{standing}");
        assert_eq!(pin["restoring_version"], serde_json::json!(by));
        assert_eq!(pin["versions"], serde_json::json!(versions));
        assert_eq!(pin["text"], serde_json::json!(versions[1]));
    };

    shown("qualifying: two", Some(2), [Some("one"), Some("two")]);
    quarantine(&p, "add", &next(&at));
    shown(
        "qualifying, restores by version 1, version 2 quarantined: one",
        Some(1),
        [Some("one"), None],
    );
    quarantine(&p, "add", &at);
    shown("not restoring, version 2 quarantined", None, [None, None]);
    quarantine(&p, "release", &next(&at));
    shown("qualifying: two", Some(2), [None, Some("two")]);
}

/// SEC-12: a version recorded after a cut quarantine that covers it still
/// restores, though recall leaves it out.
#[test]
fn a_listing_says_that_a_quarantined_version_still_restores() {
    let p = Process::new();
    let every_act = ["quarantine", "add", "--provenance", "operator"];
    assert_eq!(p.invoke(&every_act, &DEV).0, EXIT_OK);
    let at = added(&p, "one");
    let shown = |version: usize, standing: &str| {
        let (_, line, _) = p.invoke(&["pin", "list"], &DEV);
        assert_eq!(line, format!("{at} v{version} constraint 1 {standing}\n"));
        let pin = &listed(&p)[0];
        assert_eq!(
            (&pin["qualifying"], &pin["text"]),
            (&true.into(), &().into())
        );
        pin["restoring_version"].clone()
    };

    let by = shown(1, "qualifying, version 1 quarantined but still restores");
    assert_eq!(by, 1);

    p.invoke(&["pin", "edit", &at, "two"], &DEV);
    quarantine(&p, "add", &next(&at));
    let by = shown(
        2,
        "qualifying, restores by version 1, version 2 quarantined, \
         version 1 quarantined but still restores",
    );
    assert_eq!(by, 1);
}

/// SEC-12, I6: what a replaced device seat quarantined is not known, so no
/// pin is listed as restoring or not.
#[test]
fn a_listing_fails_when_an_act_of_a_replaced_device_seat_does_not_read() {
    let (p, _) = with_an_unread_act_of_a_replaced_seat();

    // The listing looks up what is quarantined too, which fails alike, so
    // the pins are also asked for alone.
    let pins = p.with_context(&DEV, |ctx| Pins::of(&Taking::open(ctx).unwrap()));
    let (code, out, err) = p.invoke(&["pin", "list"], &DEV);

    assert!(matches!(pins, Err(AdminError::Store(_))));
    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.starts_with("parinn pin list: the payload of "), "{err}");
}

/// VIEW-11: as a pin's, a candidate's quarantined text is not listed.
#[test]
fn a_candidate_quarantined_by_its_address_is_listed_without_its_text() {
    let p = Process::new();
    p.invoke(&["pin", "list"], &DEV);
    let candidate = proposed(&p, "run the tests first");
    quarantine(&p, "add", &candidate);

    let (_, line, _) = p.invoke(&["pin", "list"], &DEV);
    let (_, value, _) = p.invoke(&["pin", "list", "--json"], &DEV);

    let shown = format!("candidate {candidate} constraint assistant untrusted, quarantined\n");
    assert_eq!(line, shown);
    let value: serde_json::Value = serde_json::from_str(&value).unwrap();
    assert_eq!(value["candidates"][0]["address"], candidate);
    assert_eq!(value["candidates"][0]["text"], serde_json::Value::Null);
}

/// RCL-06, OWN-12: off a terminal the listing is a recall, which answers
/// for quarantined events with a marker.
#[test]
fn off_a_terminal_a_quarantined_pin_and_candidate_are_listed_as_a_marker_without_text() {
    let mut p = Process::new();
    let pin = added(&p, "never force push");
    let candidate = proposed(&p, "run the tests first");
    quarantine(&p, "add", &pin);
    quarantine(&p, "add", &candidate);
    // The two events lie side by side, so one marker holds both.
    let ((writer, first), (_, last)) = (
        pin.split_once(':').unwrap(),
        candidate.split_once(':').unwrap(),
    );
    let both = format!("/w/{writer}/{first}-{last}");
    p.terminal = false;

    for args in [&["pin", "list"][..], &["pin", "list", "--json"]] {
        let (code, out, err) = p.invoke(args, &DEV);

        assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{args:?}");
        let envelope: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(envelope["items"], json!([]), "{args:?}");
        let markers = envelope["quarantine_markers"].as_array().unwrap();
        assert_eq!(markers.len(), 1, "{out}");
        assert!(markers[0]["range"].as_str().unwrap().ends_with(&both));
        assert!(!out.contains("force push") && !out.contains("the tests"));
    }
}

#[test]
fn one_pin_recorded_before_a_node_identity_change_is_counted_in_the_singular() {
    let mut listed = unquarantined(Vec::new(), Vec::new(), Vec::new());
    listed.under_replaced_keys = 1;
    let mut out = Vec::new();

    listed.write(false, &mut out).unwrap();

    assert_eq!(
        String::from_utf8(out).unwrap(),
        "not listed: 1 pin recorded under a device key a node identity change replaced, \
         which does not restore on this node\n"
    );
}
