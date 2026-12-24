//! What `parinn pin list` says of a node's pins and pin candidates once
//! some of them are quarantined (PIN-10, SEC-12, VIEW-11).

use super::*;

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

/// VIEW-11: as a pin's, a candidate's quarantined text is not listed.
#[test]
fn a_listing_shows_a_quarantined_candidate_without_its_text() {
    let mut listed = unquarantined(vec![], vec![], vec![candidate()]);
    listed.quarantined.insert(candidate().address);

    let line = written_by(&listed, false);
    let value: serde_json::Value = serde_json::from_str(&written_by(&listed, true)).unwrap();

    assert!(
        line.ends_with(" constraint assistant untrusted, quarantined\n"),
        "{line}"
    );
    assert_eq!(value["candidates"][0]["text"], serde_json::Value::Null);
}
