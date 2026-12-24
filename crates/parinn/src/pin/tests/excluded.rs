//! What each verb that records a pin version says when a quarantine in
//! force already excludes that version from a restore block (SEC-12).

use super::*;

/// A process whose person quarantined every principal act, later ones
/// included, and the address of the one pin it held then.
fn quarantined() -> (Process, String) {
    let p = Process::new();
    let pin = added(&p, "Never push to main");
    let every_act = ["quarantine", "add", "--provenance", "operator"];
    let (code, _, err) = p.invoke(&every_act, &DEV);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));

    (p, pin)
}

/// What `operation` says of version `version` of `pin`.
fn said_of(operation: &str, pin: &str, version: usize) -> String {
    format!(
        "parinn {operation}: pin {pin} does not restore by version {version}: \
         a quarantine covers that version; see parinn pin list and parinn \
         quarantine list\n"
    )
}

#[test]
fn an_added_pin_that_a_quarantine_covers_is_said_not_to_restore() {
    let (p, _) = quarantined();

    let (code, out, err) = p.invoke(&["pin", "add", "Run the tests"], &DEV);

    let pin = out.trim().strip_prefix("pinned at ").unwrap();
    assert_eq!((code, err), (EXIT_OK, said_of("pin add", pin, 1)));
}

#[test]
fn an_edit_that_a_quarantine_covers_is_said_not_to_restore() {
    let (p, pin) = quarantined();

    let (code, out, err) = p.invoke(&["pin", "edit", &pin, "Ask first"], &DEV);

    assert_eq!((code, out), (EXIT_OK, format!("edited {pin}\n")));
    assert_eq!(err, said_of("pin edit", &pin, 2));
}

/// PIN-10: the pin still restores, by its earlier version.
#[test]
fn an_edit_that_a_quarantine_covers_is_said_not_to_restore_while_the_pin_does() {
    let p = Process::new();
    let edited = added(&p, "Never push to main");
    let other = added(&p, "Run the tests");
    let (writer, from) = other.split_once(':').unwrap();
    // The range reaches past the edit; it is widening, as it removes the
    // other pin.
    let range = format!("{writer}:{from}-1000");
    let (code, _, err) = p.invoke(&["quarantine", "add", "--range", &range], &DEV);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));

    let (code, _, err) = p.invoke(&["pin", "edit", &edited, "Ask first"], &DEV);

    assert_eq!((code, err), (EXIT_OK, said_of("pin edit", &edited, 2)));
    let pin = &listed(&p)[0];
    assert_eq!(
        (&pin["version"], &pin["restoring_version"]),
        (&2.into(), &1.into())
    );
}

#[test]
fn an_intent_that_a_quarantine_covers_is_said_not_to_restore() {
    let (p, _) = quarantined();
    let room = listed(&p)[0]["room"].as_str().unwrap().to_owned();

    let (code, out, err) = p.invoke(&["intent", "set", &room, "Ship it"], &DEV);

    let pin = out.trim().strip_prefix("intent set, pinned at ").unwrap();
    assert_eq!((code, err), (EXIT_OK, said_of("intent set", pin, 1)));
}

#[test]
fn a_configuration_pin_that_a_quarantine_covers_is_said_not_to_restore() {
    let (p, _) = quarantined();
    p.configure("[configuration_pin.a]\ntext = \"Run the tests\"\n");

    let (code, out, err) = p.invoke(&["configuration", "accept", "--json"], &DEV);

    let shown: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!((code, &shown["pinned"]), (EXIT_OK, &1.into()));
    let pin = &listed(&p)[1]["address"];
    let said = said_of("configuration accept", pin.as_str().unwrap(), 1);
    assert_eq!(err, said);
}

/// A cut quarantine leaves the versions recorded after it in the restore
/// block, and a fact is never in one.
#[test]
fn nothing_is_said_of_a_version_that_restores_or_a_type_that_does_not() {
    let (covered, _) = quarantined();
    let fact = covered.invoke(&["pin", "add", "--type", "fact", "CI runs on push"], &DEV);
    let p = Process::new();
    let every_act = ["quarantine", "add", "--provenance", "operator"];
    assert_eq!(p.invoke(&every_act, &DEV).0, EXIT_OK);
    let restores = p.invoke(&["pin", "add", "Run the tests"], &DEV);

    assert_eq!((fact.0, fact.2.as_str()), (EXIT_OK, ""));
    assert_eq!((restores.0, restores.2.as_str()), (EXIT_OK, ""));
}

/// Damages the acts recorded before the one that pins "Run the tests" as
/// that one is recorded, so the pins cannot be read once it is.
fn damage_with_the_next_pin(p: &Process) {
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER damage AFTER INSERT ON events \
         WHEN NEW.content LIKE '%Run the tests%' BEGIN \
         UPDATE events SET content = CAST(x'FF' AS TEXT) \
         WHERE kind = 'principal_act' AND seq < NEW.seq; END;",
    )
    .unwrap();
}

/// I6: the act stands, so the verb succeeds, says what it could not read
/// and counts it.
#[test]
fn a_pin_added_before_the_pins_failed_to_read_is_said_to_be_recorded_and_counted() {
    let (p, _) = quarantined();
    damage_with_the_next_pin(&p);

    let (code, out, err) = p.invoke(&["pin", "add", "Run the tests"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(out.starts_with("pinned at "), "{out}");
    let said = "parinn pin add: the act is recorded, but the pins cannot be read: ";
    assert!(err.starts_with(said), "{err}");
    assert_eq!(err.lines().count(), 1, "{err}");
    let last = crate::tests::audited(&p).pop().unwrap();
    let found = (last.kind.as_str(), last.operation.as_str());
    assert_eq!(found, ("failed", "pin add"));
    assert_eq!(last.counter.as_deref(), Some("pins_unread"));
    assert_eq!(
        last.detail,
        "the pins cannot be read after the act was recorded"
    );
}
