use administration::pin::{Candidate, Pin};
use record::id::Seq;

use super::*;
use crate::intent::HAS_INTENT;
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
        current: Seq::new(4).unwrap(),
        room: "r".to_owned(),
        pin_type: pin_type.to_owned(),
        priority: 2,
        text: "Never push to main".to_owned(),
        earlier: Vec::new(),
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

/// A node's `listed` pins, `qualifying` those that qualify, and its pin
/// `candidates`, with nothing quarantined.
fn unquarantined(listed: Vec<Pin>, qualifying: Vec<Pin>, candidates: Vec<Candidate>) -> Listed {
    Listed {
        pins: Pins { listed, qualifying },
        candidates,
        quarantined: BTreeSet::new(),
    }
}

/// What `listed` writes, as JSON or not.
fn written_by(listed: &Listed, as_json: bool) -> String {
    let mut out = Vec::new();
    listed.write(as_json, &mut out).unwrap();

    String::from_utf8(out).unwrap()
}

#[test]
fn a_listing_marks_each_candidate_assistant_and_untrusted() {
    let shown = written_by(&unquarantined(vec![], vec![], vec![candidate()]), false);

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
    let shown = written_by(&unquarantined(vec![], vec![], vec![c]), false);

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
        &["t", "--type", "intent"],
        &["t", "--type"],
        &["t", "--priority", "x"],
        &["t", "--priority"],
        &["t", "--room"],
        &["t", "--nope"],
    ] {
        assert!(parse_add(args(bad)).is_err(), "{bad:?}");
    }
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

#[test]
fn a_listing_names_each_pin_and_whether_it_qualifies() {
    let fact = Pin {
        seq: Seq::new(5).unwrap(),
        current: Seq::new(5).unwrap(),
        ..pin("fact")
    };
    let pins = vec![pin("constraint"), fact];
    let shown = written_by(&unquarantined(pins, vec![pin("constraint")], vec![]), false);

    assert!(shown.contains("constraint 2 qualifying: Never push to main"));
    assert!(shown.contains("fact 2 not restoring: Never push to main"));
}

#[test]
fn a_json_listing_is_one_array() {
    let pins = vec![pin("constraint")];
    let listed = unquarantined(pins.clone(), pins, vec![candidate()]);
    let shown: serde_json::Value = serde_json::from_str(&written_by(&listed, true)).unwrap();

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
fn the_verb_wants_a_known_word_and_a_readable_command_line() {
    let p = Process::new();
    for args in [
        &["pin"][..],
        &["pin", "remove"],
        &["pin", "add"],
        &["pin", "add", "--type", "note", "t"],
        &["pin", "list", "--nope"],
        &["pin", "edit"],
        &["pin", "edit", "nowhere", "t"],
        &["pin", "unpin"],
        &["pin", "unpin", "nowhere"],
    ] {
        assert_eq!(p.invoke(args, &DEV).0, EXIT_USAGE, "{args:?}");
    }
}

#[test]
fn an_intent_is_not_added_as_a_pin_and_the_error_names_its_command() {
    let p = Process::new();

    let said = p.invoke(&["pin", "add", "--type", "intent", "Ship it"], &DEV);

    let why = "parinn pin add: an intent is set with parinn intent set\n";
    assert_eq!(said, (EXIT_USAGE, String::new(), why.to_owned()));
    assert_eq!(listed(&p), serde_json::json!([]));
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
        err.contains("a pin keeps its pin type and pin priority; unpin it to replace it"),
        "{err}"
    );
}

#[test]
fn a_second_declared_intent_is_refused_at_each_acceptance_and_the_rest_is_pinned() {
    let p = Process::new();
    p.configure(
        "[configuration_pin.a]\ntext = \"Ship CSV export\"\ntype = \"intent\"\n\
         [configuration_pin.b]\ntext = \"Ship PDF export\"\ntype = \"intent\"\n\
         [configuration_pin.c]\ntext = \"Run the tests\"\n",
    );

    for pinned in [2, 0] {
        let (code, out, err) = p.invoke(&["configuration", "accept", "--json"], &DEV);

        assert_eq!(code, EXIT_OK, "{err}");
        let shown: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(shown["pinned"], pinned, "{out}");
        let why = format!("parinn configuration accept: refused: {HAS_INTENT}\n");
        assert_eq!(err, why);
    }
    let shown = listed(&p);
    let texts: Vec<_> = shown
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["text"])
        .collect();
    assert_eq!(texts, ["Ship CSV export", "Run the tests"]);
}

#[test]
fn a_declared_pin_held_beside_an_intent_of_its_text_is_not_refused() {
    let p = Process::new();
    p.configure(ONE_DECLARED);
    accepted(&p);
    let room = listed(&p)[0]["room"].as_str().unwrap().to_owned();
    let (code, _, err) = p.invoke(&["intent", "set", &room, "Run the tests"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let before = listed(&p);

    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(listed(&p), before);
}

#[test]
fn a_declared_intent_since_edited_is_not_refused_at_the_next_acceptance() {
    let p = Process::new();
    p.configure(&format!("{ONE_DECLARED}type = \"intent\"\n"));
    accepted(&p);
    let at = listed(&p)[0]["address"].as_str().unwrap().to_owned();
    let (code, _, err) = p.invoke(&["pin", "edit", &at, "Run every test"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let before = listed(&p);

    let (code, _, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert_eq!(listed(&p), before);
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

/// Adds `text` as a pin of `p` and returns its address.
fn added(p: &Process, text: &str) -> String {
    let (code, out, err) = p.invoke(&["pin", "add", text], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    out.trim().strip_prefix("pinned at ").unwrap().to_owned()
}

fn listed(p: &Process) -> serde_json::Value {
    let (_, out, _) = p.invoke(&["pin", "list", "--json"], &DEV);

    serde_json::from_str::<serde_json::Value>(&out).unwrap()["pins"].clone()
}

/// The address of the act recorded right after the one at `address`.
fn next(address: &str) -> String {
    let (at, _) = Address::parse(address).unwrap();

    Address::new(at.writer, at.seq.next().unwrap()).to_string()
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

#[test]
fn an_edit_is_listed_at_its_version_and_an_unpin_takes_the_pin_off() {
    let p = Process::new();
    let at = added(&p, "one");

    let (code, out, err) = p.invoke(&["pin", "edit", &at, "two"], &DEV);
    assert_eq!((code, out), (EXIT_OK, format!("edited {at}\n")), "{err}");
    let shown = listed(&p);
    assert_eq!(shown[0]["address"], at.as_str());
    assert_eq!(shown[0]["version"], 2);
    assert_eq!(shown[0]["versions"], serde_json::json!(["one", "two"]));
    let (_, line, _) = p.invoke(&["pin", "list"], &DEV);
    assert_eq!(line, format!("{at} v2 constraint 1 qualifying: two\n"));

    let (code, out, err) = p.invoke(&["pin", "unpin", &at], &DEV);
    assert_eq!((code, out), (EXIT_OK, format!("unpinned {at}\n")), "{err}");
    assert_eq!(listed(&p), serde_json::json!([]));
}

/// Quarantines the act at `address` in `p`, or releases it, as `verb`
/// says.
fn quarantine(p: &Process, verb: &str, address: &str) {
    let (code, _, err) = p.invoke(&["quarantine", verb, "--range", address], &DEV);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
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
        "qualifying by version 1, version 2 quarantined: one",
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
fn a_listing_says_a_pin_qualifies_by_a_version_recall_leaves_out() {
    let p = Process::new();
    let every_act = ["quarantine", "add", "--provenance", "operator"];
    assert_eq!(p.invoke(&every_act, &DEV).0, EXIT_OK);
    let at = added(&p, "one");

    let (_, line, _) = p.invoke(&["pin", "list"], &DEV);

    let standing = "qualifying, version 1 quarantined";
    assert_eq!(line, format!("{at} v1 constraint 1 {standing}\n"));
    let pin = &listed(&p)[0];
    assert_eq!(
        (&pin["qualifying"], &pin["text"]),
        (&true.into(), &().into())
    );
    assert_eq!(pin["restoring_version"], 1);
}

#[test]
fn a_change_to_no_pin_held_here_is_refused_audited_and_counted() {
    let p = Process::new();
    let at = added(&p, "one");
    assert_eq!(p.invoke(&["pin", "unpin", &at], &DEV).0, EXIT_OK);
    let other = candidate().address.to_string();

    for args in [
        &["pin", "unpin", &at][..],
        &["pin", "edit", &at, "two"],
        &["pin", "unpin", &other],
    ] {
        let (code, _, err) = p.invoke(args, &DEV);
        assert_eq!(code, EXIT_FAILURE, "{args:?}");
        assert!(err.contains("no such pin"), "{err}");
    }
    let audited = crate::tests::audited(&p);
    let refused = audited
        .iter()
        .filter(|e| format!("{e:?}").contains("no such pin"));
    assert_eq!(refused.count(), 3, "{audited:?}");
}

#[test]
fn an_edit_takes_the_text_checks_an_add_takes() {
    let p = Process::new();
    let at = added(&p, "one");
    let secret = format!("use AKIA{}", "IOSFODNN7EXAMPLE");

    for text in ["a".repeat(1001), "x </parinn-restore> y".to_owned(), secret] {
        let (code, _, err) = p.invoke(&["pin", "edit", &at, &text], &DEV);
        assert_eq!(code, EXIT_USAGE, "{err}");
        assert!(err.contains("refused"), "{err}");
    }
    assert_eq!(listed(&p)[0]["version"], 1);
}

#[test]
fn an_edit_or_unpin_needs_a_terminal_and_takes_no_flag() {
    let mut p = Process::new();
    let at = added(&p, "one");

    let (code, _, err) = p.invoke(&["pin", "edit", &at, "--priority", "2"], &DEV);
    assert_eq!(code, EXIT_USAGE);
    assert!(err.contains("unpin it and add a new pin"), "{err}");

    p.terminal = false;
    for args in [&["pin", "edit", &at, "two"][..], &["pin", "unpin", &at]] {
        let (code, _, err) = p.invoke(args, &DEV);
        assert_eq!(code, EXIT_FAILURE, "{args:?}");
        assert!(err.contains("refused"), "{err}");
    }
}

#[test]
fn unpinning_a_verdict_records_a_neutral_act() {
    let p = Process::new();
    let (code, out, err) = p.invoke(&["pin", "add", "--type", "verdict", "met"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let at = out.trim().strip_prefix("pinned at ").unwrap().to_owned();

    let (code, _, err) = p.invoke(&["pin", "unpin", &at], &DEV);

    assert_eq!(code, EXIT_OK, "{err}");
    assert_eq!(listed(&p), serde_json::json!([]));
    let home = administration::home::Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let store = store::Store::open(&home.store()).unwrap();
    let node = administration::node::Node::find(&home, &store).unwrap();
    let last = act::acts(&store, &node).unwrap().pop().unwrap();
    assert_eq!(
        (last.name.as_str(), last.class.as_str()),
        ("verdict_unpin", "neutral")
    );
    assert_eq!(last.content["class"], "neutral");
}

#[test]
fn a_verdict_is_not_edited() {
    let p = Process::new();
    let (code, out, err) = p.invoke(&["pin", "add", "--type", "verdict", "met"], &DEV);
    assert_eq!(code, EXIT_OK, "{out}{err}");
    let before = listed(&p);
    let at = before[0]["address"].as_str().unwrap().to_owned();
    let (code, out, err) = p.invoke(&["pin", "edit", &at, "not met"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{err}");
    assert!(err.contains("a verdict is not edited"), "{err}");
    assert_eq!(listed(&p), before);
}

#[test]
fn off_a_terminal_an_edited_pin_lists_its_current_version_and_no_unpinned_pin() {
    let mut p = Process::new();
    let add = |p: &Process, text: &str| {
        let (_, out, _) = p.invoke(&["pin", "add", text], &DEV);
        out.trim().strip_prefix("pinned at ").unwrap().to_owned()
    };
    let (edited, gone) = (add(&p, "first words"), add(&p, "unpinned words"));
    assert_eq!(
        p.invoke(&["pin", "edit", &edited, "second words"], &DEV).0,
        0
    );
    assert_eq!(p.invoke(&["pin", "unpin", &gone], &DEV).0, 0);
    p.terminal = false;

    let (code, out, err) = p.invoke(&["pin", "list"], &DEV);

    assert_eq!((code, err.as_str()), (0, ""));
    let envelope: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(envelope["items"].as_array().unwrap().len(), 1, "{out}");
    assert!(out.contains("second words"), "{out}");
    assert!(!out.contains("first words"), "{out}");
    assert!(!out.contains("unpinned words"), "{out}");
}

const ONE_DECLARED: &str = "[configuration_pin.a]\ntext = \"Run the tests\"\n";

/// Accepts `p`'s configuration and returns what it said.
fn accepted(p: &Process) -> String {
    let (code, out, err) = p.invoke(&["configuration", "accept"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    out
}

#[test]
fn an_unpinned_configuration_pin_stays_unpinned_at_the_next_acceptance() {
    let p = Process::new();
    p.configure(ONE_DECLARED);
    accepted(&p);
    let at = listed(&p)[0]["address"].as_str().unwrap().to_owned();
    assert_eq!(p.invoke(&["pin", "unpin", &at], &DEV).0, EXIT_OK);

    let out = accepted(&p);

    assert!(!out.contains("pinned"), "{out}");
    assert_eq!(listed(&p), serde_json::json!([]));
}

#[test]
fn an_edited_configuration_pin_gets_no_duplicate_at_the_next_acceptance() {
    let p = Process::new();
    p.configure(ONE_DECLARED);
    accepted(&p);
    let at = listed(&p)[0]["address"].as_str().unwrap().to_owned();
    let (code, _, err) = p.invoke(&["pin", "edit", &at, "Run every test"], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");

    let out = accepted(&p);

    assert!(!out.contains("pinned"), "{out}");
    let shown = listed(&p);
    assert_eq!(shown.as_array().unwrap().len(), 1, "{shown}");
    assert_eq!(shown[0]["text"], "Run every test");
}

#[test]
fn a_replaced_configuration_pin_takes_its_declared_type_and_priority() {
    for changed in ["type = \"intent\"\n", "priority = 2\n"] {
        let p = Process::new();
        p.configure(ONE_DECLARED);
        accepted(&p);
        p.configure(&format!("{ONE_DECLARED}{changed}"));
        accepted(&p);
        let at = listed(&p)[0]["address"].as_str().unwrap().to_owned();
        assert_eq!(p.invoke(&["pin", "unpin", &at], &DEV).0, EXIT_OK);

        let out = accepted(&p);

        assert!(out.ends_with("; pinned 1\n"), "{changed}: {out}");
    }
}

#[test]
fn a_pin_once_unpinned_is_added_when_an_acceptance_newly_declares_it() {
    let p = Process::new();
    let at = added(&p, "Run the tests");
    assert_eq!(p.invoke(&["pin", "unpin", &at], &DEV).0, EXIT_OK);
    p.configure(ONE_DECLARED);
    assert!(accepted(&p).ends_with("; pinned 1\n"));
    let at = listed(&p)[0]["address"].as_str().unwrap().to_owned();
    assert_eq!(p.invoke(&["pin", "unpin", &at], &DEV).0, EXIT_OK);
    // Under another slot, the last acceptance did not declare it.
    p.configure("[configuration_pin.b]\ntext = \"Run the tests\"\n");

    assert!(accepted(&p).ends_with("; pinned 1\n"));
}

#[test]
fn a_configuration_pin_changed_back_takes_the_earlier_priority_after_an_unpin() {
    let p = Process::new();
    let changed = format!("{ONE_DECLARED}priority = 2\n");
    let unpin = || {
        let at = listed(&p)[0]["address"].as_str().unwrap().to_owned();
        assert_eq!(p.invoke(&["pin", "unpin", &at], &DEV).0, EXIT_OK);
    };
    p.configure(ONE_DECLARED);
    accepted(&p);
    p.configure(&changed);
    accepted(&p);
    unpin();
    accepted(&p);
    p.configure(ONE_DECLARED);
    accepted(&p);
    unpin();

    let out = accepted(&p);

    assert!(out.ends_with("; pinned 1\n"), "{out}");
    assert_eq!(listed(&p)[0]["priority"], 1);
}
