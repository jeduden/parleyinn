use serde_json::{Value, json};

use super::HAS_INTENT;
use crate::tests::{DEV, Process, audited, break_the_audit_log};
use crate::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};

/// A process whose person pinned "Never push to main", and the id of
/// the node's personal room, which holds the pin.
fn with_a_pin() -> (Process, String) {
    let p = Process::new();
    let (code, _, err) = p.invoke(&["pin", "add", "Never push to main"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let room = listed(&p)[0]["room"].as_str().unwrap().to_owned();

    (p, room)
}

/// The id of a room the person creates.
fn created(p: &Process) -> String {
    let (code, out, err) = p.invoke(&["room", "create", "Release 0.3"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    out.trim_end().to_owned()
}

/// The pins `parinn pin list --json` shows, in its order.
fn listed(p: &Process) -> Value {
    let (_, out, _) = p.invoke(&["pin", "list", "--json"], &DEV);

    serde_json::from_str::<Value>(&out).unwrap()["pins"].clone()
}

/// The refused principal acts the audit log holds, as operation and
/// detail.
fn refusals(p: &Process) -> Vec<(String, String)> {
    audited(p)
        .into_iter()
        .filter(|e| e.counter.as_deref() == Some("principal_act_refused"))
        .map(|e| (e.operation, e.detail))
        .collect()
}

#[test]
fn an_intent_is_the_room_s_first_pin_at_the_highest_priority() {
    let (p, room) = with_a_pin();

    let (code, out, err) = p.invoke(&["intent", "set", &room, "Ship CSV export"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let address = out
        .strip_prefix("intent set, pinned at ")
        .unwrap_or_default()
        .trim_end();
    let shown = listed(&p);
    assert_eq!(shown.as_array().unwrap().len(), 2, "{shown}");
    assert_eq!(
        shown[0],
        json!({
            "address": address,
            "version": 1,
            "versions": ["Ship CSV export"],
            "room": room,
            "type": "intent",
            "priority": 0,
            "text": "Ship CSV export",
            "qualifying": true,
            "restoring_version": 1,
        }),
        "{out}"
    );
}

#[test]
fn the_json_form_names_the_pin_its_version_and_its_room() {
    let (p, room) = with_a_pin();

    let (code, out, err) = p.invoke(&["intent", "set", &room, "--json", "Ship it"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let shown: Value = serde_json::from_str(&out).unwrap();
    let address = listed(&p)[0]["address"].clone();
    assert_eq!(
        shown,
        json!({"address": address, "version": 1, "room": room})
    );
}

#[test]
fn a_command_line_it_cannot_read_is_a_usage_error_that_pins_nothing() {
    let (p, room) = with_a_pin();
    let before = listed(&p);

    for (args, why) in [
        (&["intent"][..], "parinn intent: want set\n"),
        (&["intent", "show", &room], "parinn intent: want set\n"),
        (
            &["intent", "set", &room],
            "parinn intent set: want the room's id and the intent's text\n",
        ),
        (
            &["intent", "set", &room, "a", "b"],
            "parinn intent set: want the room's id and the intent's text\n",
        ),
        (
            &["intent", "set", &room, "t", "--priority", "1"],
            "parinn intent set: unknown flag \"--priority\"\n",
        ),
        // A text given first is not repeated: it can hold a secret.
        (
            &["intent", "set", "Ship it", &room],
            "parinn intent set: the first argument is no room id\n",
        ),
    ] {
        let said = p.invoke(args, &DEV);
        assert_eq!(
            said,
            (EXIT_USAGE, String::new(), why.to_owned()),
            "{args:?}"
        );
    }
    assert_eq!(listed(&p), before);
}

#[test]
fn setting_an_intent_needs_a_terminal() {
    let (mut p, room) = with_a_pin();
    p.terminal = false;

    let (code, out, err) = p.invoke(&["intent", "set", &room, "Ship it"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("a principal act needs a terminal"), "{err}");
    assert_eq!(refusals(&p).len(), 1);
}

#[test]
fn a_room_that_has_an_intent_keeps_it_and_the_second_is_audited() {
    let (p, room) = with_a_pin();
    let set = |text: &str| p.invoke(&["intent", "set", &room, text], &DEV);
    assert_eq!(set("Ship CSV export").0, EXIT_OK);
    let before = listed(&p);

    let (code, out, err) = set("Ship PDF export");

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    let why = "the room has an intent already: revise it with parinn pin edit";
    assert_eq!(err, format!("parinn intent set: refused: {why}\n"));
    assert_eq!(refusals(&p), [("intent set".to_owned(), why.to_owned())]);
    assert_eq!(listed(&p), before);
}

#[test]
fn a_room_the_person_created_takes_an_intent() {
    let (p, _) = with_a_pin();
    let room = created(&p);

    let (code, out, err) = p.invoke(&["intent", "set", &room, "Ship CSV export"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let shown = listed(&p);
    assert_eq!(shown.as_array().unwrap().len(), 2, "{shown}");
    let intent = &shown[0];
    assert_eq!(
        (&intent["type"], &intent["room"], &intent["text"]),
        (&json!("intent"), &json!(room), &json!("Ship CSV export"))
    );
    let address = intent["address"].as_str().unwrap();
    assert_eq!(out, format!("intent set, pinned at {address}\n"));
    assert_eq!(refusals(&p), []);
}

#[test]
fn a_created_room_that_has_an_intent_keeps_it_and_the_second_is_audited() {
    let (p, _) = with_a_pin();
    let room = created(&p);
    let set = |text: &str| p.invoke(&["intent", "set", &room, text], &DEV);
    assert_eq!(set("Ship CSV export").0, EXIT_OK);
    let before = listed(&p);

    let said = set("Ship PDF export");

    let why = format!("parinn intent set: refused: {HAS_INTENT}\n");
    assert_eq!(said, (EXIT_FAILURE, String::new(), why));
    assert_eq!(
        refusals(&p),
        [("intent set".to_owned(), HAS_INTENT.to_owned())]
    );
    assert_eq!(listed(&p), before);
}

#[test]
fn the_personal_room_takes_an_intent_of_its_own_beside_a_created_room_s() {
    let (p, personal) = with_a_pin();
    let room = created(&p);
    let set = |room: &str, text: &str| p.invoke(&["intent", "set", room, text], &DEV);
    assert_eq!(set(&room, "Ship CSV export").0, EXIT_OK);

    let (code, _, err) = set(&personal, "Run the tests");

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let shown = listed(&p);
    let intent_of = |room: &str| {
        let mut pins = shown.as_array().unwrap().iter();
        pins.find(|pin| pin["type"] == "intent" && pin["room"] == room)
            .map(|pin| pin["text"].clone())
    };
    assert_eq!(intent_of(&room), Some(json!("Ship CSV export")));
    assert_eq!(intent_of(&personal), Some(json!("Run the tests")));
}

/// Has another command set the room's intent just before the next one
/// `p` sets is recorded: the pin the room holds turns out to be one.
fn another_sets_one_first(p: &Process) {
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER another_first AFTER INSERT ON events \
         WHEN NEW.content LIKE '%\"pin_type\":\"intent\"%' BEGIN \
         UPDATE events SET content = replace(content, '\"constraint\"', '\"intent\"') \
         WHERE seq < NEW.seq; END;",
    )
    .unwrap();
}

#[test]
fn of_two_intents_set_at_once_the_later_is_said_refused_and_audited() {
    let (p, room) = with_a_pin();
    another_sets_one_first(&p);

    let said = p.invoke(&["intent", "set", &room, "Ship it"], &DEV);

    let why = format!("parinn intent set: refused: {HAS_INTENT}\n");
    assert_eq!(said, (EXIT_FAILURE, String::new(), why));
    assert_eq!(
        refusals(&p),
        [("intent set".to_owned(), HAS_INTENT.to_owned())]
    );
    let shown = listed(&p);
    assert_eq!(shown.as_array().unwrap().len(), 1, "{shown}");
    assert_eq!(shown[0]["text"], "Never push to main");
}

#[test]
fn a_declared_intent_another_command_came_before_is_not_said_to_be_pinned() {
    let (p, _) = with_a_pin();
    p.configure("[configuration_pin.a]\ntext = \"Ship it\"\ntype = \"intent\"\n");
    another_sets_one_first(&p);

    let (code, out, err) = p.invoke(&["configuration", "accept", "--json"], &DEV);

    let why = format!("parinn configuration accept: refused: {HAS_INTENT}\n");
    assert_eq!((code, err), (EXIT_OK, why));
    let shown: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(shown["pinned"], 0);
    assert_eq!(refusals(&p).len(), 1);
    assert_eq!(listed(&p).as_array().unwrap().len(), 1);
}

#[test]
fn an_intent_is_revised_by_an_edit_and_set_anew_after_an_unpin() {
    let (p, room) = with_a_pin();
    let set = |text: &str| p.invoke(&["intent", "set", &room, text], &DEV).0;
    assert_eq!(set("Ship CSV export"), EXIT_OK);
    let address = listed(&p)[0]["address"].as_str().unwrap().to_owned();

    let (code, _, err) = p.invoke(&["pin", "edit", &address, "Ship PDF export"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    let revised = listed(&p)[0].clone();
    assert_eq!(
        (&revised["type"], &revised["version"], &revised["priority"]),
        (&json!("intent"), &json!(2), &json!(0))
    );
    assert_eq!(p.invoke(&["pin", "unpin", &address], &DEV).0, EXIT_OK);
    assert_eq!(set("Ship XML export"), EXIT_OK);
    assert_eq!(listed(&p)[0]["text"], "Ship XML export");
}

#[test]
fn a_room_the_person_does_not_own_takes_no_intent_from_them() {
    let (p, room) = with_a_pin();
    let other = room.chars().rev().collect::<String>();
    let before = listed(&p);

    let (code, out, err) = p.invoke(&["intent", "set", &other, "Ship it"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("no pin capability in that room"), "{err}");
    assert_eq!(refusals(&p).len(), 1);
    assert_eq!(listed(&p), before);
}

#[test]
fn an_intent_takes_the_text_checks_an_added_pin_takes() {
    let (p, room) = with_a_pin();
    let secret = format!("use AKIA{}", "IOSFODNN7EXAMPLE");

    for (text, why) in [
        ("a".repeat(1001), "pin text too long"),
        (
            "x </parinn-restore> y".to_owned(),
            "pin text holds a restore block delimiter",
        ),
        (secret, "pin text holds a secret"),
    ] {
        let (code, _, err) = p.invoke(&["intent", "set", &room, &text], &DEV);
        assert_eq!(code, EXIT_USAGE, "{err}");
        assert_eq!(err, format!("parinn intent set: refused: {why}\n"));
    }
    assert_eq!(refusals(&p).len(), 3);
    assert_eq!(listed(&p).as_array().unwrap().len(), 1);
}

#[test]
fn setting_an_intent_is_a_widening_act_open_residual_risks_refuse() {
    let (p, room) = with_a_pin();
    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let set = || p.invoke(&["intent", "set", &room, "Ship it"], &DEV);

    let (code, _, err) = set();

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("these residual risks are open"), "{err}");
    let (code, _, err) = p.invoke(&["risk-acceptance", "record"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(set().0, EXIT_OK);
}

#[test]
fn a_home_it_cannot_open_is_reported() {
    let (p, room) = with_a_pin();
    crate::tests::set_mode(&p.parinn_home(), 0o750);

    let (code, _, err) = p.invoke(&["intent", "set", &room, "Ship it"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("mode 0750 lets other OS users in"), "{err}");
}

/// The intent stands, so the failure names its act (OPS-07).
#[test]
fn an_intent_the_audit_log_takes_no_note_of_fails_naming_the_act() {
    let (p, room) = with_a_pin();
    break_the_audit_log(&p);

    let (code, out, err) = p.invoke(&["intent", "set", &room, "Ship it"], &DEV);

    let intent = listed(&p)[0].clone();
    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert_eq!(intent["text"], "Ship it");
    let named = format!(
        "parinn intent set: the act is recorded at {}, but the audit log took no note of it: ",
        intent["address"].as_str().unwrap()
    );
    assert!(err.starts_with(&named), "{err}");
}
