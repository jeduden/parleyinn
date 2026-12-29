//! Pins in a room the principal created, which this node's device seat in
//! that room records (LANE-35, OWN-02).

use super::noted::{note, noted};
use super::*;
use crate::tests::{audited, break_the_audit_log, mend_the_audit_log};

/// Creates a room of `p` and returns its id.
fn created(p: &Process) -> String {
    let (code, out, err) = p.invoke(&["room", "create", "work"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    out.trim().to_owned()
}

/// Adds `text` as a pin of the room `room`.
fn added_in(p: &Process, room: &str, text: &str) -> String {
    let (code, out, err) = p.invoke(&["pin", "add", "--room", room, text], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    out.trim().strip_prefix("pinned at ").unwrap().to_owned()
}

/// The names of the principal acts in the writer of `address`.
fn acts_beside(p: &Process, address: &str) -> Vec<String> {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = store::Store::open(&home.store()).unwrap();
    let (address, _) = record::id::Address::parse(address).unwrap();

    store
        .log(address.writer)
        .unwrap()
        .into_iter()
        .filter(|s| s.link.header.kind == record::event::EventKind::PrincipalAct)
        .filter_map(|s| s.content)
        .map(|c| c["act"].as_str().unwrap().to_owned())
        .collect()
}

/// Asserts that `args` succeed in `p` and say nothing on standard error,
/// and returns what they print.
fn quiet(p: &Process, args: &[&str]) -> String {
    let (code, out, err) = p.invoke(args, &DEV);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{args:?}");

    out
}

/// SEC-12, PIN-10: a pin of a created room restores to a run that joins it,
/// and no quarantine excludes it.
#[test]
fn a_pin_version_recorded_in_a_created_room_is_not_said_to_be_quarantined() {
    let p = Process::new();
    let room = created(&p);

    let pin = quiet(&p, &["pin", "add", "--room", &room, "room pin"]);
    let at = pin.trim().strip_prefix("pinned at ").unwrap();
    quiet(&p, &["pin", "edit", at, "edited"]);
    quiet(&p, &["intent", "set", &room, "Ship it"]);
}

/// SEC-12: a writer's seqs are its own, so a quarantine of acts in the
/// personal room names no pin of a created room.
#[test]
fn a_quarantine_in_the_personal_room_names_no_pin_of_a_created_room() {
    let p = Process::new();
    let personal = added(&p, "personal pin");
    let room = created(&p);
    let at = added_in(&p, &room, "room pin");
    let (writer, _) = personal.split_once(':').unwrap();

    let every_act = format!("{writer}:1-1000");
    let said = quiet(&p, &["quarantine", "add", "--range", &every_act]);

    assert!(said.contains(&personal), "{said}");
    assert!(!said.contains(&at), "{said}");
}

/// PIN-10: a quarantine names the pins of a created room as it does the
/// personal room's, and so does the verb that records a later version.
#[test]
fn a_quarantine_of_a_created_room_says_what_its_pins_no_longer_restore_by() {
    let p = Process::new();
    let room = created(&p);
    let at = added_in(&p, &room, "room pin");

    let said = quiet(&p, &["quarantine", "add", "--room", &room]);
    assert!(
        said.contains(&format!("pin {at} no longer restores")),
        "{said}"
    );

    let (code, _, err) = p.invoke(&["pin", "edit", &at, "edited"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let excluded = format!("pin {at} does not restore by version 2: a quarantine covers");
    assert!(err.contains(&excluded), "{err}");

    let said = quiet(&p, &["quarantine", "release", "--room", &room]);
    assert!(
        said.contains(&format!("pin {at} restores by version 2")),
        "{said}"
    );
}

/// SEC-12: a cut quarantine names the last version it had seen in the
/// room, so an earlier version it matched stays out of a restore block
/// once a widening one takes the later.
#[test]
fn an_earlier_version_a_cut_quarantine_matched_in_a_created_room_does_not_come_back() {
    let p = Process::new();
    let room = created(&p);
    let at = added_in(&p, &room, "one");
    quiet(&p, &["pin", "edit", &at, "two"]);
    let (writer, seq) = at.split_once(':').unwrap();
    let second = format!("{writer}:{}", seq.parse::<u64>().unwrap() + 1);

    let said = quiet(&p, &["quarantine", "add", "--range", &at]);
    assert!(
        said.contains(&format!("pin {at} restores by version 2")),
        "{said}"
    );

    let said = quiet(&p, &["quarantine", "add", "--range", &second]);
    assert!(
        said.contains(&format!("pin {at} no longer restores")),
        "{said}"
    );
}

/// VIEW-11: as a personal room's pin, one of a created room is listed
/// without its quarantined text.
#[test]
fn a_quarantined_pin_of_a_created_room_is_listed_without_its_text() {
    let p = Process::new();
    let room = created(&p);
    let at = added_in(&p, &room, "room pin");
    quiet(&p, &["quarantine", "add", "--range", &at]);

    let line = quiet(&p, &["pin", "list"]);

    let standing = "not restoring, version 1 quarantined";
    let expected = format!("{at} v1 constraint 1 in room {room} {standing}\n");
    assert_eq!(line, expected);
    let shown = &listed(&p)[0];
    assert_eq!(shown["qualifying"], false);
    assert_eq!(shown["restoring_version"], serde_json::Value::Null);
    assert_eq!(shown["text"], serde_json::Value::Null);
}

#[test]
fn a_pin_in_a_created_room_is_recorded_by_this_node_s_device_seat_in_it() {
    let p = Process::new();
    let personal = added(&p, "personal pin");
    let room = created(&p);

    let at = added_in(&p, &room, "room pin");

    assert_ne!(at.split(':').next(), personal.split(':').next());
    assert_eq!(acts_beside(&p, &at), ["pin_add"]);
    let shown = listed(&p);
    assert_eq!(shown.as_array().unwrap().len(), 2);
    assert_eq!(shown[1]["address"], at.as_str());
    assert_eq!(shown[1]["room"], room.as_str());
    let (_, text, _) = p.invoke(&["pin", "list"], &DEV);
    assert!(text.contains(&format!(
        "{at} v1 constraint 1 in room {room} qualifying: room pin
"
    )));
    assert!(text.contains(&format!(
        "{personal} v1 constraint 1 qualifying: personal pin
"
    )));
}

#[test]
fn an_edit_and_an_unpin_of_a_room_s_pin_are_that_room_s_acts() {
    let p = Process::new();
    let personal = added(&p, "personal pin");
    let room = created(&p);
    let at = added_in(&p, &room, "room pin");

    let (code, _, err) = p.invoke(&["pin", "edit", &at, "edited"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let (code, _, err) = p.invoke(&["pin", "unpin", &at], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    assert_eq!(acts_beside(&p, &at), ["pin_add", "pin_edit", "pin_unpin"]);
    assert_eq!(acts_beside(&p, &personal), ["pin_add"]);
    let shown = listed(&p);
    assert_eq!(shown.as_array().unwrap().len(), 1);
    assert_eq!(shown[0]["address"], personal.as_str());
}

/// OPS-07: an act on a pin of a created room is a principal act too.
#[test]
fn an_added_edited_and_unpinned_pin_of_a_created_room_is_noted_in_the_audit_log() {
    let p = Process::new();
    let room = created(&p);
    let at = added_in(&p, &room, "room pin");
    quiet(&p, &["pin", "edit", &at, "edited"]);
    quiet(&p, &["pin", "unpin", &at]);

    let expected = [
        note("pin add", "pin added"),
        note("pin edit", "pin edited"),
        note("pin unpin", "pin unpinned"),
    ];
    assert_eq!(noted(&p), expected);
}

/// OPS-07: an act on a pin of a created room owes its entry under its own
/// address there until the audit log takes it.
#[test]
fn an_act_in_a_created_room_the_audit_log_takes_no_note_of_stays_owed_its_entry() {
    let p = Process::new();
    let room = created(&p);
    let at = added_in(&p, &room, "room pin");
    let (writer, _) = at.split_once(':').unwrap();
    let edit = format!("{writer}:3");
    let entries_of_edit = || {
        let entries = audited(&p).into_iter();
        entries
            .filter(|e| e.act.is_some_and(|act| act.to_string() == edit))
            .count()
    };
    break_the_audit_log(&p);

    let (code, _, err) = p.invoke(&["pin", "edit", &at, "edited"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains(&format!("recorded at {edit}, but")), "{err}");
    mend_the_audit_log(&p);
    let (code, _, err) = p.invoke(&["doctor"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains(&format!("writes: {edit}")), "{err}");
    assert_eq!(entries_of_edit(), 0);
    quiet(&p, &["pin", "unpin", &at]);
    assert_eq!(entries_of_edit(), 1);
    assert_eq!(p.invoke(&["doctor"], &DEV).0, EXIT_OK);
}

#[test]
fn a_pin_in_a_room_where_this_node_has_no_device_seat_is_refused() {
    let p = Process::new();
    created(&p);
    let unknown = record::id::RoomId::derive(&[9; 32], &[9; 16]).to_string();

    let (code, _, err) = p.invoke(&["pin", "add", "--room", &unknown, "t"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("no pin capability in that room"), "{err}");
    assert_eq!(listed(&p), serde_json::json!([]));
}

#[test]
fn off_a_terminal_the_listing_holds_no_pin_of_a_room_no_run_has_a_seat_in() {
    let mut p = Process::new();
    added(&p, "personal pin");
    let room = created(&p);
    added_in(&p, &room, "room pin");
    p.terminal = false;

    let (code, out, err) = p.invoke(&["pin", "list"], &DEV);

    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.contains("personal pin"), "{out}");
    assert!(!out.contains("room pin"), "{out}");
}

#[test]
fn a_configuration_pin_is_still_added_when_another_room_holds_its_text() {
    let p = Process::new();
    let room = created(&p);
    added_in(&p, &room, "Never push to main");
    p.configure(DECLARED);

    let out = accepted(&p);

    assert!(out.contains("pinned 2"), "{out}");
}

/// REC-24, I6: a new device key has no device seat in a room created under
/// the one it replaced, and none of the replaced key's pins restores, so
/// the list counts what it leaves out.
#[test]
fn the_pin_list_counts_the_pins_left_under_a_replaced_device_key() {
    let mut p = Process::new();
    let id = p.dir.path().join("machine-id");
    std::fs::write(&id, "first").unwrap();
    p.node_identity = Some(id.clone());
    let room = created(&p);
    added_in(&p, &room, "of the room");
    let unpinned = added_in(&p, &room, "unpinned since");
    quiet(&p, &["pin", "unpin", &unpinned]);
    quiet(&p, &["pin", "add", "of the personal room"]);
    let listed = quiet(&p, &["pin", "list"]);
    assert!(!listed.contains("replaced"), "{listed}");

    std::fs::write(&id, "second").unwrap();
    quiet(&p, &["pin", "add", "Never push to main"]);

    let listed = quiet(&p, &["pin", "list"]);
    let [own, left] = listed.lines().collect::<Vec<_>>()[..] else {
        panic!("{listed}");
    };
    assert!(own.ends_with("Never push to main"), "{own}");
    assert_eq!(
        left,
        "not listed: 2 pins recorded under a device key a node identity change replaced, \
         which do not restore on this node"
    );
    let listed: serde_json::Value =
        serde_json::from_str(&quiet(&p, &["pin", "list", "--json"])).unwrap();
    assert_eq!(listed["pins"].as_array().unwrap().len(), 1);
    assert_eq!(listed["pins_before_node_identity_change"], 2);
}
