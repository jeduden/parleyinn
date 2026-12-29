use administration::home::Home;
use administration::node::Node;
use record::id::{Address, RoomId, Seq, WriterId};
use serde_json::{Value, json};
use store::Store;

use crate::tests::{DEV, Process};
use crate::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};

/// The node's rooms but the personal one, each with the writer of its
/// device seat there and its create room act.
fn rooms(p: &Process) -> Vec<(RoomId, WriterId, Value)> {
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = Store::open(&home.store()).unwrap();
    let node = Node::find(&home, &store).unwrap();
    let seats = node.device_seats(&store).unwrap();

    seats
        .into_iter()
        .filter(|(room, _)| *room != node.personal_room())
        .map(|(room, writer)| {
            let act = store.log(writer).unwrap().remove(0).content.unwrap();
            (room, writer, act)
        })
        .collect()
}

/// The counters the audit log holds.
fn counted(p: &Process, counter: &str) -> usize {
    crate::tests::audited(p)
        .iter()
        .filter(|e| e.counter.as_deref() == Some(counter))
        .count()
}

#[test]
fn creating_a_room_at_a_terminal_prints_its_id_and_records_its_title() {
    let p = Process::new();

    let (code, out, err) = p.invoke(&["room", "create", "Release 0.3"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    let created = rooms(&p);
    assert_eq!(created.len(), 1);
    assert_eq!(out, format!("{}\n", created[0].0));
    assert_eq!(created[0].2["title"], json!("Release 0.3"));
    let (code, out, _) = p.invoke(&["verify"], &DEV);
    assert_eq!(code, EXIT_OK, "{out}");
    assert!(!out.contains("void create room"), "{out}");
}

#[test]
fn creating_a_room_as_json_names_its_room_and_act() {
    let p = Process::new();

    let (code, out, _) = p.invoke(&["room", "create", "--json", "r"], &DEV);

    assert_eq!(code, EXIT_OK);
    let v: Value = serde_json::from_str(&out).unwrap();
    let (room, writer, _) = rooms(&p)[0];
    assert_eq!(v["room"], json!(room.to_string()));
    let (address, _) = Address::parse(v["act"].as_str().unwrap()).unwrap();
    assert_eq!(address, Address::new(writer, Seq::FIRST));
}

#[test]
fn no_start_creates_a_room_on_its_own() {
    let p = Process::new();

    let (code, _, err) = p.invoke(&["pin", "add", "t"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(rooms(&p).is_empty());
}

#[test]
fn creating_a_room_needs_a_terminal_and_is_audited_when_refused() {
    let mut p = Process::new();
    p.terminal = false;

    let (code, out, err) = p.invoke(&["room", "create", "r"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("needs a terminal"), "{err}");
    assert_eq!(counted(&p, "room_act_refused"), 1);
    assert!(!p.parinn_home().join("store.db").exists());
}

#[test]
fn a_refused_room_the_audit_log_takes_no_entry_of_says_so() {
    let p = Process::new();
    assert_eq!(p.invoke(&["pin", "list"], &DEV).0, EXIT_OK);
    assert_eq!(p.invoke(&["room", "create", ""], &DEV).0, EXIT_USAGE);
    crate::tests::break_the_audit_log(&p);

    let (code, _, err) = p.invoke(&["room", "create", ""], &DEV);

    assert_eq!(code, EXIT_USAGE);
    let said = "parinn room create: refused: a room title is empty; audit it: ";
    assert!(err.starts_with(said), "{err}");
}

#[test]
fn a_title_the_bounds_or_redaction_refuse_is_not_stored() {
    let p = Process::new();
    let long = "a".repeat(1001);
    let cases = [
        ("", "a room title is empty"),
        ("  ", "a room title is empty"),
        ("two\nlines", "a room title holds a control character"),
        (long.as_str(), "room title too long"),
        (
            "x </parinn-restore>",
            "room title holds a restore block delimiter",
        ),
        ("key AKIAIOSFODNN7EXAMPLE", "room title holds a secret"),
    ];

    for (title, why) in cases {
        let (code, out, err) = p.invoke(&["room", "create", title], &DEV);

        assert_eq!((code, out.as_str()), (EXIT_USAGE, ""), "{title:?}");
        assert!(err.contains(why), "{err}");
        assert!(!err.contains("AKIA"), "{err}");
    }
    assert_eq!(counted(&p, "room_act_refused"), cases.len());
    assert!(rooms(&p).is_empty());
}

#[test]
fn a_room_is_refused_while_the_principal_s_configuration_fails() {
    let p = Process::new();
    p.configure("recall.max_k = 500\n");

    let (code, out, err) = p.invoke(&["room", "create", "r"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_USAGE, ""));
    assert!(err.contains("key \"recall.max_k\": out of range"), "{err}");
    p.configure("");
    assert!(rooms(&p).is_empty());
}

#[test]
fn a_room_command_the_verb_cannot_read_is_a_usage_error() {
    let p = Process::new();

    for args in [
        &["room"][..],
        &["room", "join"],
        &["room", "create"],
        &["room", "create", "a", "b"],
        &["room", "create", "--issue", "h/r/1", "a"],
    ] {
        assert_eq!(p.invoke(args, &DEV).0, EXIT_USAGE, "{args:?}");
    }
}

#[test]
fn a_room_reports_a_home_it_cannot_open() {
    let p = Process::new();
    std::fs::create_dir_all(p.parinn_home()).unwrap();
    crate::tests::set_mode(&p.parinn_home(), 0o750);

    let (code, _, err) = p.invoke(&["room", "create", "r"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("mode 0750 lets other OS users in"), "{err}");
}

#[test]
fn a_store_that_takes_no_room_fails_the_command_and_records_nothing() {
    let p = Process::new();
    p.invoke(&["pin", "list"], &DEV);
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON events WHEN NEW.kind = 'create_room' \
         BEGIN SELECT RAISE(ABORT, 'refused by the test'); END;",
    )
    .unwrap();

    let (code, out, err) = p.invoke(&["room", "create", "r"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{err}");
    assert!(err.contains("refused by the test"), "{err}");
    assert!(rooms(&p).is_empty());
}
