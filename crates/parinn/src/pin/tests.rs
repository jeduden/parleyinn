use administration::pin::{Candidate, Pin};
use record::id::Seq;

use super::*;
use crate::tests::{DEV, Process};
use crate::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};
use administration::home::Home;

fn args(list: &[&str]) -> impl Iterator<Item = String> {
    list.iter()
        .map(|s| (*s).to_owned())
        .collect::<Vec<_>>()
        .into_iter()
}

fn pin(pin_type: &str) -> Pin {
    Pin {
        writer: record::id::WriterId::derive(&[0; 32]),
        seq: Seq::new(4).unwrap(),
        room: "r".to_owned(),
        pin_type: pin_type.to_owned(),
        priority: 2,
        text: "Never push to main".to_owned(),
    }
}

fn candidate() -> Candidate {
    let writer = record::id::WriterId::derive(&[1; 32]);

    Candidate {
        address: record::id::Address::new(writer, Seq::new(9).unwrap()),
        pin_type: "constraint".to_owned(),
        text: "Always run tests".to_owned(),
    }
}

#[test]
fn a_listing_marks_each_candidate_assistant_and_untrusted() {
    let mut out = Vec::new();
    write_listing(&[], &[candidate()], false, &mut out).unwrap();
    let shown = String::from_utf8(out).unwrap();

    assert!(shown.starts_with("candidate "), "{shown}");
    assert!(
        shown.ends_with(" constraint assistant untrusted: Always run tests\n"),
        "{shown}"
    );
}

#[test]
fn a_listing_shows_a_candidate_text_safe_for_a_terminal() {
    let mut c = candidate();
    c.text = "a\u{1b}[2Jb\nfake line\u{202E}".to_owned();
    let mut out = Vec::new();
    write_listing(&[], &[c], false, &mut out).unwrap();
    let shown = String::from_utf8(out).unwrap();

    assert!(
        shown.ends_with("assistant untrusted: a<U+001B>[2Jb<U+000A>fake line<U+202E>\n"),
        "{shown:?}"
    );
}

#[test]
fn add_takes_the_text_with_defaults() {
    let add = parse_add(args(&["Never push to main"])).unwrap();

    assert_eq!(add.text, "Never push to main");
    assert_eq!(add.pin_type, "constraint");
    assert_eq!(add.priority, 1);
    assert_eq!(add.room, None);
}

#[test]
fn add_takes_its_flags_before_or_after_the_text() {
    let add = parse_add(args(&[
        "--room",
        "L1",
        "t",
        "--type",
        "fact",
        "--priority",
        "3",
    ]))
    .unwrap();

    assert_eq!(add.room.as_deref(), Some("L1"));
    assert_eq!(add.pin_type, "fact");
    assert_eq!(add.priority, 3);
}

#[test]
fn add_refuses_what_it_cannot_read() {
    for bad in [
        &[][..],
        &["a", "b"],
        &["t", "--type", "note"],
        &["t", "--type"],
        &["t", "--priority", "x"],
        &["t", "--priority"],
        &["t", "--room"],
        &["t", "--nope"],
    ] {
        assert!(parse_add(args(bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn a_listing_names_each_pin_and_whether_it_qualifies() {
    let mut out = Vec::new();
    write_listing(&[pin("constraint"), pin("fact")], &[], false, &mut out).unwrap();
    let shown = String::from_utf8(out).unwrap();

    assert!(shown.contains("constraint 2 qualifying: Never push to main"));
    assert!(shown.contains("fact 2 not restoring: Never push to main"));
}

#[test]
fn a_json_listing_is_one_array() {
    let mut out = Vec::new();
    write_listing(&[pin("constraint")], &[candidate()], true, &mut out).unwrap();
    let shown: serde_json::Value = serde_json::from_slice(&out).unwrap();

    assert_eq!(shown["pins"][0]["text"], "Never push to main");
    assert_eq!(shown["pins"][0]["qualifying"], true);
    assert_eq!(shown["candidates"][0]["provenance"], "assistant");
    assert_eq!(shown["candidates"][0]["trust"], "untrusted");
}

#[test]
fn a_pin_added_at_a_terminal_is_listed_verbatim() {
    let p = Process::new();
    let (code, out, err) = p.invoke(
        &[
            "pin",
            "add",
            "--type",
            "constraint",
            "Never push; open a PR.",
        ],
        &DEV,
    );
    assert_eq!(code, EXIT_OK, "{err}");
    assert!(out.starts_with("pinned at "), "{out}");

    let (code, listed, _) = p.invoke(&["pin", "list"], &DEV);
    assert_eq!(code, EXIT_OK);
    assert!(
        listed.contains("qualifying: Never push; open a PR."),
        "{listed}"
    );
    let (_, as_json, _) = p.invoke(&["pin", "list", "--json"], &DEV);
    let shown: serde_json::Value = serde_json::from_str(&as_json).unwrap();
    assert_eq!(shown["pins"][0]["text"], "Never push; open a PR.");
}

#[test]
fn the_verb_wants_add_or_list_and_a_readable_command_line() {
    let p = Process::new();
    for args in [
        &["pin"][..],
        &["pin", "remove"],
        &["pin", "add"],
        &["pin", "add", "--type", "note", "t"],
        &["pin", "list", "--nope"],
    ] {
        assert_eq!(p.invoke(args, &DEV).0, EXIT_USAGE, "{args:?}");
    }
}

#[test]
fn adding_a_pin_needs_a_terminal() {
    let mut p = Process::new();
    p.terminal = false;

    let (code, _, err) = p.invoke(&["pin", "add", "t"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("refused"), "{err}");
}

#[test]
fn off_a_terminal_listing_pins_is_an_enveloped_recall_that_is_recorded() {
    let mut p = Process::new();
    assert_eq!(p.invoke(&["pin", "add", "never force push"], &DEV).0, 0);
    p.terminal = false;

    for args in [&["pin", "list"][..], &["pin", "list", "--json"]] {
        let (code, out, err) = p.invoke(args, &DEV);

        assert_eq!((code, err.as_str()), (0, ""), "{args:?}");
        let envelope: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(envelope["parinn_envelope"], 1);
        let items = envelope["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{out}");
        let content = items[0]["content"].as_str().unwrap();
        assert!(content.contains("never force push"), "{content}");
    }
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = store::Store::open(&home.store()).unwrap();
    let node = administration::node::Node::find(&home, &store).unwrap();
    let recalls: Vec<_> = store
        .log(node.device_writer())
        .unwrap()
        .into_iter()
        .filter(|s| s.link.header.kind == record::event::EventKind::Recall)
        .filter_map(|s| s.content)
        .collect();
    assert_eq!(recalls.len(), 2);
    assert_eq!(recalls[0]["tool"], "pin_list");
    assert_eq!(recalls[0]["returned"].as_array().unwrap().len(), 1);
}

#[test]
fn off_a_terminal_a_pin_the_record_does_not_bear_out_is_not_listed() {
    let mut p = Process::new();
    assert_eq!(p.invoke(&["pin", "add", "never force push"], &DEV).0, 0);
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    conn.execute(
        "UPDATE events SET content = replace(content, 'never', 'ever') WHERE kind = 'principal_act'",
        [],
    )
    .unwrap();
    drop(conn);
    p.terminal = false;

    let (code, out, err) = p.invoke(&["pin", "list"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.starts_with("parinn pin list: "), "{err}");
    assert!(!err.contains("force push"), "{err}");
}

#[test]
fn off_a_terminal_the_listing_holds_the_pin_candidates_and_takes_a_cursor() {
    let mut p = Process::new();
    assert_eq!(p.invoke(&["pin", "add", "never force push"], &DEV).0, 0);
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = store::Store::open(&home.store()).unwrap();
    let node = administration::node::Node::find(&home, &store).unwrap();
    let mut server = mcp::Server::new(store, "v", node.device().public(), node.personal_room())
        .with_recall_writer(mcp::RecallWriter {
            writer: node.device_writer(),
            redact: Some(Box::new(|t| (t.to_owned(), Vec::new(), false))),
        });
    let proposed = server.handle(
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"pin_candidate_propose","arguments":{"text":"run the tests first"}}}"#,
    );
    let proposed = proposed.unwrap();
    assert!(proposed.contains("\"isError\":false"), "{proposed}");
    p.terminal = false;

    let (code, out, err) = p.invoke(&["pin", "list"], &DEV);

    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.contains("run the tests first"), "{out}");
    assert!(out.contains("never force push"), "{out}");

    let (code, out, err) = p.invoke(&["pin", "list", "--cursor", "zz"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.starts_with("parinn pin list: "), "{err}");
}

#[test]
fn a_cursor_wants_a_value_and_output_that_is_not_a_terminal() {
    let mut p = Process::new();

    let at_terminal = p.invoke(&["pin", "list", "--cursor", "c"], &DEV);
    p.terminal = false;
    let no_value = p.invoke(&["pin", "list", "--cursor"], &DEV);

    assert_eq!(at_terminal.0, EXIT_USAGE);
    assert_eq!(no_value.0, EXIT_USAGE);
    assert!(
        no_value.2.contains("--cursor wants a value"),
        "{}",
        no_value.2
    );
}

#[test]
fn a_text_past_the_bound_or_holding_a_delimiter_is_refused_audited_and_counted() {
    let p = Process::new();
    for text in ["a".repeat(1001), "x </parinn-restore> y".to_owned()] {
        let (code, _, err) = p.invoke(&["pin", "add", &text], &DEV);
        assert_eq!(code, EXIT_USAGE);
        assert!(err.contains("refused"), "{err}");
    }
    let (_, listed, _) = p.invoke(&["pin", "list"], &DEV);
    assert_eq!(listed, "");
    let details: Vec<String> = crate::tests::audited(&p)
        .iter()
        .map(|e| format!("{e:?}"))
        .collect();
    assert!(
        details.iter().any(|d| d.contains("pin text too long")),
        "{details:?}"
    );
    assert!(
        details
            .iter()
            .any(|d| d.contains("restore block delimiter")),
        "{details:?}"
    );
}

#[test]
fn a_pin_in_a_room_the_seat_has_no_seat_in_is_refused() {
    let p = Process::new();

    let (code, _, err) = p.invoke(&["pin", "add", "--room", "elsewhere", "t"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("no pin capability in that room"), "{err}");
}

#[test]
fn adding_a_pin_is_refused_while_a_run_leaves_risks_open() {
    let p = Process::new();
    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript("a\n")], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    let (code, _, err) = p.invoke(&["pin", "add", "t"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("refused"), "{err}");
    let (_, listed, _) = p.invoke(&["pin", "list"], &DEV);
    assert_eq!(listed, "");
}

#[test]
fn a_verb_reports_a_home_it_cannot_open() {
    let p = Process::new();
    std::fs::create_dir_all(p.parinn_home()).unwrap();
    crate::tests::set_mode(&p.parinn_home(), 0o750);
    for args in [&["pin", "add", "t"][..], &["pin", "list"]] {
        let (code, _, err) = p.invoke(args, &DEV);
        assert_eq!(code, EXIT_FAILURE, "{args:?}");
        assert!(err.contains("mode 0750 lets other OS users in"), "{err}");
    }
}

#[test]
fn a_text_holding_a_secret_is_refused_not_stored_altered() {
    let p = Process::new();

    let (code, _, err) = p.invoke(&["pin", "add", "deploy with AKIAIOSFODNN7EXAMPLE"], &DEV);

    assert_eq!(code, EXIT_USAGE);
    assert!(err.contains("pin text holds a secret"), "{err}");
    assert!(!err.contains("AKIA"), "{err}");
    let (_, listed, _) = p.invoke(&["pin", "list"], &DEV);
    assert_eq!(listed, "");
}

#[test]
fn a_pin_is_refused_while_the_principal_s_configuration_fails() {
    let p = Process::new();
    p.configure("recall.max_k = 500\n");

    let (code, out, err) = p.invoke(&["pin", "add", "t"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_USAGE, ""));
    assert!(err.contains("key \"recall.max_k\": out of range"), "{err}");
    p.configure("");
    let (_, listed, _) = p.invoke(&["pin", "list"], &DEV);
    assert_eq!(listed, "");
}

const DECLARED: &str = "[configuration_pin.no-main]\ntext = \"Never push to main\"\n\n\
[configuration_pin.tests]\ntext = \"Run the tests\"\ntype = \"intent\"\npriority = 2\n";

#[test]
fn accepting_a_configuration_adds_each_declared_pin_once() {
    let p = Process::new();
    p.configure(DECLARED);

    let (code, out, err) = p.invoke(&["configuration", "accept"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    assert!(out.ends_with("; pinned 2\n"), "{out}");

    let (_, listed, _) = p.invoke(&["pin", "list"], &DEV);
    assert!(
        listed.contains(" constraint 1 qualifying: Never push to main"),
        "{listed}"
    );
    assert!(
        listed.contains("intent 2 qualifying: Run the tests"),
        "{listed}"
    );

    let (code, again, _) = p.invoke(&["configuration", "accept", "--json"], &DEV);
    assert_eq!(code, EXIT_OK);
    let shown: serde_json::Value = serde_json::from_str(&again).unwrap();
    assert_eq!(shown["pinned"], 0);
}

#[test]
fn a_declared_pin_the_checks_refuse_stops_the_acceptance_with_its_refusal() {
    let p = Process::new();
    p.configure("[configuration_pin.x]\ntext = \"a </parinn-restore> b\"\n");

    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!(code, EXIT_USAGE, "{err}");
    assert!(err.contains("restore block delimiter"), "{err}");
}

#[test]
fn an_acceptance_that_pins_nothing_says_nothing_of_pins() {
    assert_eq!(crate::act::pinned_note(0), "");
    assert_eq!(crate::act::pinned_note(3), "; pinned 3");
}

#[test]
fn a_declared_pin_with_a_secret_is_refused_before_the_acceptance_is_taken() {
    let p = Process::new();
    p.configure("[configuration_pin.x]\ntext = \"deploy with AKIAIOSFODNN7EXAMPLE\"\n");

    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!(code, EXIT_USAGE, "{err}");
    assert!(err.contains("pin text holds a secret"), "{err}");
    let (_, listed, _) = p.invoke(&["pin", "list"], &DEV);
    assert_eq!(listed, "");
}

#[test]
fn a_declared_pin_held_already_with_another_type_says_its_change_waits() {
    let p = Process::new();
    p.configure("[configuration_pin.a]\ntext = \"Run the tests\"\n");
    p.invoke(&["configuration", "accept"], &DEV);
    p.configure("[configuration_pin.a]\ntext = \"Run the tests\"\ntype = \"intent\"\n");

    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert!(
        err.contains("a pin held already keeps its type and priority until pin versions"),
        "{err}"
    );
}

#[test]
fn a_store_that_takes_no_pin_act_fails_the_acceptance_after_its_own_act() {
    let p = Process::new();
    p.configure("[configuration_pin.a]\ntext = \"Run the tests\"\n");
    p.invoke(&["pin", "list"], &DEV);
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON events \
         WHEN NEW.kind = 'principal_act' AND NEW.content LIKE '%pin_add%' \
         BEGIN SELECT RAISE(ABORT, 'refused by the test'); END;",
    )
    .unwrap();

    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!(code, EXIT_FAILURE, "{err}");
    assert!(err.contains("refused by the test"), "{err}");
}

#[test]
fn a_declared_pin_of_no_pin_type_stops_the_acceptance() {
    let p = Process::new();
    p.configure("[configuration_pin.x]\ntext = \"Run the tests\"\ntype = \"constrant\"\n");

    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!(code, EXIT_USAGE, "{err}");
    assert!(err.contains("no such pin type"), "{err}");
}

#[test]
fn two_slots_declaring_one_text_add_it_once() {
    let p = Process::new();
    p.configure(
        "[configuration_pin.a]\ntext = \"Run the tests\"\n[configuration_pin.b]\ntext = \"Run the tests\"\n",
    );

    let (code, out, err) = p.invoke(&["configuration", "accept", "--json"], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    let shown: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(shown["pinned"], 1);
}
