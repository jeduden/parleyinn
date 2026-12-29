//! What the audit log holds of each pin act: the act noted once it is
//! recorded, or the act named when the log takes no note of it (I6).

use super::*;
use crate::tests::{audited, break_the_audit_log};

/// The operation and detail of each pin act `p`'s audit log notes.
pub(super) fn noted(p: &Process) -> Vec<(String, String)> {
    audited(p)
        .into_iter()
        .filter(|e| e.kind == audit::entry::PRINCIPAL_ACT && e.detail.starts_with("pin "))
        .map(|e| {
            assert_eq!(e.counter, None);
            (e.operation, e.detail)
        })
        .collect()
}

pub(super) fn note(operation: &str, detail: &str) -> (String, String) {
    (operation.to_owned(), detail.to_owned())
}

#[test]
fn an_added_edited_and_unpinned_pin_is_noted_in_the_audit_log() {
    let p = Process::new();
    let pin = added(&p, "Never push to main");
    assert_eq!(p.invoke(&["pin", "edit", &pin, "Ask first"], &DEV).0, 0);
    assert_eq!(p.invoke(&["pin", "unpin", &pin], &DEV).0, 0);

    let expected = [
        note("pin add", "pin added"),
        note("pin edit", "pin edited"),
        note("pin unpin", "pin unpinned"),
    ];
    assert_eq!(noted(&p), expected);
}

#[test]
fn an_intent_and_a_configuration_pin_are_noted_under_their_own_verb() {
    let p = Process::new();
    added(&p, "Never push to main");
    let room = listed(&p)[0]["room"].as_str().unwrap().to_owned();
    assert_eq!(p.invoke(&["intent", "set", &room, "Ship it"], &DEV).0, 0);
    p.configure("[configuration_pin.a]\ntext = \"Run the tests\"\n");
    assert_eq!(p.invoke(&["configuration", "accept"], &DEV).0, 0);

    let expected = [
        note("pin add", "pin added"),
        note("intent set", "pin added"),
        note("configuration accept", "pin added"),
    ];
    assert_eq!(noted(&p), expected);
}

#[test]
fn a_refused_pin_is_not_noted_as_added() {
    let p = Process::new();

    let (code, _, _) = p.invoke(&["pin", "add", "--room", "r-other", "text"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(noted(&p), []);
}

/// The act stands, so the failure names it: adding the pin again would
/// make a second one.
#[test]
fn a_pin_act_the_audit_log_takes_no_note_of_fails_naming_the_act() {
    let p = Process::new();
    let pin = added(&p, "Never push to main");
    let refused = p.invoke(&["pin", "add", "--room", "r-other", "text"], &DEV);
    assert_eq!(refused.0, EXIT_FAILURE);
    break_the_audit_log(&p);

    let (code, out, err) = p.invoke(&["pin", "add", "Run the tests"], &DEV);

    let second = listed(&p)[1]["address"].as_str().unwrap().to_owned();
    let said = format!(
        "parinn pin add: the act is recorded at {second}, \
         but the audit log took no note of it: "
    );
    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.starts_with(&said), "{err}");
    for change in [vec!["pin", "edit", &pin, "Ask"], vec!["pin", "unpin", &pin]] {
        let (code, _, err) = p.invoke(&change, &DEV);

        assert_eq!(code, EXIT_FAILURE);
        assert!(err.contains("but the audit log took no note"), "{err}");
    }
}

#[test]
fn a_message_adds_why_the_audit_log_took_no_entry_and_nothing_when_it_did() {
    assert_eq!(also_unaudited(Ok(())), "");
    assert_eq!(also_unaudited::<()>(Err("full".into())), "; audit it: full");
}
