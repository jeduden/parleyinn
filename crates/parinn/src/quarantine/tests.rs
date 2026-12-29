use administration::home::Home;
use record::id::{RoomId, SeatId, WriterId};
use serde_json::Value;
use store::Store;

use super::*;
use crate::tests::unread_acts::{
    lose_payloads, with_a_large_act, with_an_unread_act_of_a_replaced_seat,
};
use crate::tests::{DEV, Process, audited, break_the_audit_log};
use crate::{EXIT_FAILURE, EXIT_OK, EXIT_USAGE};

const LINES: &str = "one\ntwo\nthree\n";

/// A process whose node ingested `LINES`, and the run's writer.
fn with_a_run() -> (Process, WriterId) {
    let p = Process::new();
    let (code, _, err) = p.invoke(&["ingest", "--path", &p.transcript(LINES)], &DEV);
    assert_eq!(code, EXIT_OK, "{err}");
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let writer = Store::open(&home.store()).unwrap().ingested_runs().unwrap()[0].writer;

    (p, writer)
}

fn parsed(args: &[&str]) -> Result<Asked, String> {
    parse(args.iter().map(|a| (*a).to_owned()))
}

#[test]
fn the_command_line_names_a_verb_one_selector_and_a_reason() {
    let writer = WriterId::derive(&[1; 32]).to_string();
    let seat = SeatId::derive(&RoomId::derive(&[1; 32], &[2; 16]), &[1; 32]).to_string();
    let room = RoomId::derive(&[1; 32], &[2; 16]).to_string();

    assert_eq!(
        parsed(&["add", "--run", "r-1", "--reason", "suspect content"]),
        Ok(Asked::Add {
            selector: Wanted::Done(Selector::run("r-1").unwrap()),
            reason: "suspect content".to_owned()
        })
    );
    assert_eq!(
        parsed(&["add", "--range", "A1:100-200"]),
        Ok(Asked::Add {
            selector: Wanted::Range("A1:100-200".to_owned()),
            reason: String::new()
        })
    );
    assert_eq!(
        parsed(&["release", "--writer", "A2"]),
        Ok(Asked::Release {
            selector: Wanted::Writer("A2".to_owned())
        })
    );
    assert_eq!(
        parsed(&["list", "--json"]),
        Ok(Asked::List { as_json: true })
    );
    assert_eq!(parsed(&["list"]), Ok(Asked::List { as_json: false }));
    for (flag, value) in [
        ("--author", seat.as_str()),
        ("--room", room.as_str()),
        ("--provenance", "web"),
        ("--flag", "instruction_like"),
        ("--since", "2026-01-01T00:00:00Z"),
    ] {
        assert!(
            matches!(
                parsed(&["add", flag, value]),
                Ok(Asked::Add {
                    selector: Wanted::Done(_),
                    ..
                })
            ),
            "{flag}"
        );
    }
    let _ = writer;
}

#[test]
fn a_command_line_that_names_no_verb_or_a_wrong_selector_is_a_usage_error() {
    for (args, why) in [
        (&[][..], "want add, release or list"),
        (&["nothing"], "want add, release or list"),
        (
            &["show", "--run", "r"],
            "show, the forensic view, waits for the room view (VIEW-11)",
        ),
        (&["add"], "add wants a selector, such as --run ID"),
        (&["release"], "release wants a selector, such as --run ID"),
        (&["add", "--run", "r", "--room", "x"], "want one selector"),
        (&["add", "--run"], "--run wants a value"),
        (
            &["add", "--run", "two words"],
            "a run name is letters, digits and - _ . / :",
        ),
        (&["add", "--author", "x"], "--author wants a seat id"),
        (&["add", "--room", "x"], "--room wants a room id"),
        (&["add", "--provenance", "x"], "not a provenance class"),
        (
            &["add", "--flag", "X"],
            "a flag is lowercase letters and underscores",
        ),
        (
            &["add", "--since", "x"],
            "a time is RFC 3339, such as 2026-01-01T00:00:00Z",
        ),
        (
            &["add", "--run", "r", "--bogus"],
            "unknown flag \"--bogus\"",
        ),
        (&["add", "--run", "r", "stray"], "unexpected \"stray\""),
        (
            &["release", "--run", "r", "--reason", "x"],
            "release states no reason",
        ),
        (&["list", "--run", "r"], "list takes no selector"),
        (&["list", "--reason", "x"], "list takes no selector"),
    ] {
        assert_eq!(parsed(args), Err(why.to_owned()), "{args:?}");
    }
    assert_eq!(
        Process::new().invoke(&["quarantine", "add"], &DEV),
        (
            EXIT_USAGE,
            String::new(),
            "parinn quarantine: add wants a selector, such as --run ID\n".into()
        )
    );
}

#[test]
fn a_quarantine_is_added_as_a_cut_act_that_states_its_selector_and_reason() {
    let (p, writer) = with_a_run();

    let (code, out, err) = p.invoke(
        &[
            "quarantine",
            "add",
            "--range",
            "A1:2-2",
            "--reason",
            "suspect\u{1b}[31m content",
        ],
        &DEV,
    );

    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
    assert!(
        out.starts_with(&format!("quarantined range {writer}:2-2; act ")),
        "{out}"
    );
    let acts = crate::tests::recorded(&p);
    let added = acts.iter().find(|a| a["act"] == "quarantine_add").unwrap();
    assert_eq!(added["class"], "cut");
    assert_eq!(added["selector"]["writer"], writer.to_string());
    assert_eq!(added["reason"], "suspect\u{1b}[31m content");
}

/// Runs `parinn` with `args` in `p`, which must succeed, and returns what
/// it printed.
fn done_in(p: &Process, args: &[&str]) -> String {
    let (code, out, err) = p.invoke(args, &DEV);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{args:?}");

    out
}

/// Adds `text` as a pin of `p`'s node and returns the pin's address.
fn pinned(p: &Process, text: &str) -> String {
    let out = done_in(p, &["pin", "add", text]);

    out.trim().strip_prefix("pinned at ").unwrap().to_owned()
}

/// The class each quarantine `p` recorded states, in order.
fn classes(p: &Process) -> Vec<Value> {
    crate::tests::recorded(p)
        .into_iter()
        .filter(|a| a["act"] == "quarantine_add")
        .map(|a| a["class"].clone())
        .collect()
}

/// SEC-12: the version a pin restores by decides, not that the selector
/// matches one of its versions.
#[test]
fn a_quarantine_is_widening_when_it_removes_a_pin_version_from_a_restore_block() {
    let p = Process::new();
    let pin = pinned(&p, "first words");
    done_in(&p, &["pin", "edit", &pin, "second words"]);

    done_in(&p, &["quarantine", "add", "--range", &pin]);
    assert_eq!(classes(&p), ["cut"], "an earlier version");
    let every_act = ["quarantine", "add", "--provenance", "operator"];
    done_in(&p, &every_act);
    assert_eq!(classes(&p), ["cut", "widening"]);
    done_in(&p, &every_act);
    assert_eq!(classes(&p), ["cut", "widening", "cut"], "nothing is left");
}

#[test]
fn the_help_says_when_a_quarantine_is_a_widening_act() {
    let help = done_in(&Process::new(), &["help"]);
    let (_, from_add) = help.split_once("\n  quarantine add ").unwrap();
    let (add, _) = from_add.split_once("\n  quarantine release ").unwrap();
    let said = add.split_whitespace().collect::<Vec<_>>().join(" ");

    let class = "(cut; widening when it removes a pin version from a restore block)";
    assert!(said.ends_with(class), "{said}");
}

/// Runs `parinn quarantine` with `args` in `p` and returns what it said
/// after the line that names the act.
fn said_of_pins(p: &Process, args: &[&str]) -> Vec<String> {
    let out = done_in(p, &[&["quarantine"], args].concat());

    out.lines().skip(1).map(str::to_owned).collect()
}

/// PIN-10: `parinn pin list` names a pin by its first version's address
/// alone, so these lines are where a principal finds another version's.
#[test]
fn an_add_or_release_says_by_which_version_each_pin_it_covers_restores_now() {
    let p = Process::new();
    let pin = pinned(&p, "first words");
    done_in(&p, &["pin", "edit", &pin, "second words"]);

    let by_second = said_of_pins(&p, &["add", "--range", &pin]);
    let second = by_second[0]
        .strip_prefix(&format!("pin {pin} restores by version 2, at "))
        .unwrap();
    assert_eq!(by_second.len(), 1);

    assert_eq!(
        said_of_pins(&p, &["add", "--range", second]),
        [format!("pin {pin} no longer restores")]
    );
    assert_eq!(
        said_of_pins(&p, &["release", "--range", &pin]),
        [format!("pin {pin} restores by version 1, at {pin}")]
    );
    assert_eq!(said_of_pins(&p, &["release", "--range", second]), by_second);
}

/// SEC-12: such a quarantine keeps every pin out of a restore block, so its
/// release names each that restores again.
#[test]
fn a_release_of_a_quarantine_that_does_not_read_says_which_pins_restore_again() {
    let p = Process::new();
    let (first, second) = (pinned(&p, "one"), pinned(&p, "two"));
    done_in(&p, &["quarantine", "add", "--range", &first]);
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    let damage = "UPDATE events SET content = json_set(content, '$.selector', 'x') \
                  WHERE json_valid(content) AND json_extract(content, '$.act') = 'quarantine_add'";
    assert_eq!(conn.execute(damage, []).unwrap(), 1);
    drop(conn);

    let listed = done_in(&p, &["quarantine", "list"]);
    let range = listed.strip_prefix("range ").unwrap();
    let act = range.split_once('-').unwrap().0;

    assert_eq!(
        said_of_pins(&p, &["release", "--range", act]),
        [&first, &second].map(|pin| format!("pin {pin} restores by version 1, at {pin}"))
    );
}

#[test]
fn an_add_says_nothing_of_a_pin_it_does_not_cover_or_whose_type_does_not_restore() {
    let p = Process::new();
    let (first, second) = (pinned(&p, "one"), pinned(&p, "two"));
    done_in(&p, &["pin", "add", "--type", "fact", "three"]);

    assert_eq!(
        said_of_pins(&p, &["add", "--range", &first]),
        [format!("pin {first} no longer restores")]
    );
    assert_eq!(
        said_of_pins(&p, &["add", "--provenance", "operator"]),
        [
            format!("pin {first} still does not restore"),
            format!("pin {second} no longer restores"),
        ]
    );
}

/// SEC-12: a release takes back one selector's quarantines, so a pin that
/// another covers stays out of the restore block.
#[test]
fn a_pin_another_quarantine_covers_is_said_not_to_restore_still() {
    let p = Process::new();
    let pin = pinned(&p, "one");
    let every_act = ["--provenance", "operator"];
    said_of_pins(&p, &["add", "--range", &pin]);
    let still = [format!("pin {pin} still does not restore")];

    let added = said_of_pins(&p, &[&["add"], &every_act[..]].concat());
    let released = said_of_pins(&p, &["release", "--range", &pin]);

    assert_eq!((&added[..], &released[..]), (&still[..], &still[..]));
    assert_eq!(
        said_of_pins(&p, &[&["release"], &every_act[..]].concat()),
        [format!("pin {pin} restores by version 1, at {pin}")]
    );
}

/// OWN-22, SEC-12: the refusal says why the act is widening, by the pins
/// and versions it would remove, and records nothing.
#[test]
fn a_widening_quarantine_is_refused_while_residual_risks_are_open_naming_what_it_removes() {
    let (p, _) = with_a_run();
    done_in(&p, &["risk-acceptance", "record"]);
    let (one, two) = (pinned(&p, "one"), pinned(&p, "two"));
    done_in(&p, &["pin", "edit", &two, "two, edited"]);
    done_in(&p, &["risk-acceptance", "withdraw"]);

    let (code, out, err) = p.invoke(&["quarantine", "add", "--provenance", "operator"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.contains("these residual risks are open"), "{err}");
    let why = format!(
        "\nparinn quarantine add: it would remove version 1 of pin {one}, version 2 of pin {two} \
         from restore blocks, so it is a widening act (SEC-12)\n"
    );
    assert!(err.ends_with(&why), "{err}");
    assert!(classes(&p).is_empty());
    done_in(&p, &["quarantine", "add", "--run", "r-1"]);
    assert_eq!(classes(&p), ["cut"], "a cut one needs a terminal alone");
}

/// The class explains a refusal alone: an act the gate permits can still
/// fail to be recorded.
#[test]
fn a_widening_quarantine_that_is_not_recorded_says_only_what_failed() {
    let p = Process::new();
    let pin = pinned(&p, "one");
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON events \
         BEGIN SELECT RAISE(ABORT, 'refused by the test'); END;",
    )
    .unwrap();

    let (code, out, err) = p.invoke(&["quarantine", "add", "--range", &pin], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert!(err.starts_with("parinn quarantine add: "), "{err}");
    assert!(err.ends_with("refused by the test\n"), "{err}");
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(classes(&p).is_empty());
}

#[test]
fn the_list_shows_the_quarantines_in_force_safely_and_in_json() {
    let (p, writer) = with_a_run();
    p.invoke(
        &[
            "quarantine",
            "add",
            "--range",
            "A1:2-2",
            "--reason",
            "suspect\u{1b}[31m content",
        ],
        &DEV,
    );

    let (code, listed, _) = p.invoke(&["quarantine", "list"], &DEV);

    assert_eq!(code, EXIT_OK);
    assert!(
        listed.starts_with(&format!("range {writer}:2-2; act ")),
        "{listed}"
    );
    assert!(
        listed
            .trim_end()
            .ends_with("reason: suspect<U+001B>[31m content"),
        "{listed}"
    );
    let (_, json, _) = p.invoke(&["quarantine", "list", "--json"], &DEV);
    let got: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(got["quarantines"][0]["reason"], "suspect\u{1b}[31m content");
}

#[test]
fn a_release_is_a_widening_act_and_the_list_is_empty_after_it() {
    let (p, writer) = with_a_run();
    p.invoke(&["quarantine", "add", "--range", "A1:2-2"], &DEV);
    assert_eq!(p.invoke(&["risk-acceptance", "record"], &DEV).0, EXIT_OK);

    let (code, out, _) = p.invoke(&["quarantine", "release", "--range", "A1:2-2"], &DEV);

    assert_eq!(code, EXIT_OK);
    assert!(
        out.starts_with(&format!("released range {writer}:2-2; act ")),
        "{out}"
    );
    let released = crate::tests::recorded(&p)
        .into_iter()
        .find(|a| a["act"] == "quarantine_release")
        .unwrap();
    assert_eq!(released["class"], "widening");
    let (_, nothing, _) = p.invoke(&["quarantine", "list"], &DEV);
    assert_eq!(nothing, "nothing is quarantined\n");
    let notes: Vec<String> = audited(&p)
        .into_iter()
        .filter(|e| e.kind == "principal_act" && e.operation.starts_with("quarantine"))
        .map(|e| e.detail)
        .collect();
    assert!(notes.ends_with(&[
        "quarantine added".to_owned(),
        "quarantine released".to_owned()
    ]));
}

#[test]
fn a_writer_is_selected_by_its_label_or_id() {
    let (p, writer) = with_a_run();

    for text in ["A1", &writer.to_string()] {
        let (code, out, err) = p.invoke(&["quarantine", "add", "--writer", text], &DEV);

        assert_eq!((code, err.as_str()), (EXIT_OK, ""), "{text}");
        assert!(
            out.starts_with(&format!("quarantined writer {writer}; act ")),
            "{out}"
        );
    }
    let (code, _, err) = p.invoke(&["quarantine", "add", "--writer", "A99"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("no writer has that label"), "{err}");
}

#[test]
fn a_release_of_a_selector_no_quarantine_holds_is_refused() {
    let (p, _) = with_a_run();

    let (code, out, err) = p.invoke(&["quarantine", "release", "--run", "nobody"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert_eq!(
        err,
        "parinn quarantine release: no quarantine holds that selector\n"
    );
}

#[test]
fn a_cut_quarantine_needs_a_terminal_alone_and_its_release_the_risk_acceptance_too() {
    let (mut p, _) = with_a_run();
    p.terminal = false;
    let (code, _, err) = p.invoke(&["quarantine", "add", "--run", "r-1"], &DEV);
    assert_eq!(code, EXIT_FAILURE);
    assert!(
        err.contains("refused: a principal act needs a terminal"),
        "{err}"
    );
    p.terminal = true;

    let (code, _, err) = p.invoke(&["quarantine", "add", "--run", "r-1"], &DEV);
    assert_eq!(
        (code, err.as_str()),
        (EXIT_OK, ""),
        "a cut act needs no risk acceptance"
    );
    let (code, _, err) = p.invoke(&["quarantine", "release", "--run", "r-1"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("residual risks are open"), "{err}");
    let (code, _, _) = p.invoke(&["risk-acceptance", "record"], &DEV);
    assert_eq!(code, EXIT_OK);
    let (code, _, err) = p.invoke(&["quarantine", "release", "--run", "r-1"], &DEV);
    assert_eq!((code, err.as_str()), (EXIT_OK, ""));
}

#[test]
fn a_list_in_a_home_that_never_started_starts_it_and_finds_nothing() {
    let p = Process::new();

    assert_eq!(
        p.invoke(&["quarantine", "list"], &DEV),
        (EXIT_OK, "nothing is quarantined\n".into(), String::new())
    );
}

#[test]
fn a_list_and_an_act_in_a_home_of_a_newer_store_fail_saying_why() {
    let (p, _) = with_a_run();
    let home = Home::locate(Some(p.parinn_home().as_os_str()), None).unwrap();
    let conn = rusqlite::Connection::open(home.store()).unwrap();
    conn.execute(
        "UPDATE meta SET value = '9' WHERE key = 'schema_version'",
        [],
    )
    .unwrap();
    drop(conn);

    for args in [
        &["quarantine", "list"][..],
        &["quarantine", "add", "--run", "r"],
    ] {
        let (code, _, err) = p.invoke(args, &DEV);

        assert_eq!(code, EXIT_FAILURE, "{args:?}");
        assert!(err.contains("newer than this parinn's"), "{err}");
    }
}

/// I6: what fails once the act is recorded does not read as an act that
/// was not taken.
#[test]
fn a_quarantine_the_audit_log_took_no_note_of_is_said_to_be_recorded() {
    let p = Process::new();
    let pin = pinned(&p, "one");
    done_in(&p, &["quarantine", "add", "--run", "r-1"]);
    break_the_audit_log(&p);

    let (code, out, err) = p.invoke(&["quarantine", "add", "--range", &pin], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    let effect = format!("pin {pin} no longer restores\n");
    assert!(out.ends_with(&effect), "what it did is said: {out}");
    let said = "parinn quarantine add: the act is recorded at ";
    assert!(err.starts_with(said), "{err}");
    assert!(
        err.contains("but the audit log took no note of it: "),
        "{err}"
    );
    assert_eq!(classes(&p), ["cut", "widening"], "it is in the record");
}

#[test]
fn a_quarantine_after_which_the_pins_do_not_read_is_said_to_be_recorded() {
    let p = Process::new();
    let pin = pinned(&p, "one");
    let conn = rusqlite::Connection::open(p.parinn_home().join("store.db")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER damage AFTER INSERT ON events \
         WHEN NEW.content LIKE '%quarantine_add%' BEGIN \
         UPDATE events SET content = CAST(x'FF' AS TEXT) \
         WHERE kind = 'principal_act' AND seq < NEW.seq; END;",
    )
    .unwrap();

    let (code, out, err) = p.invoke(&["quarantine", "add", "--range", &pin], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    let said = "parinn quarantine add: the act is recorded, but the pins cannot be read: ";
    assert!(err.starts_with(said), "{err}");
    let act = "SELECT count(*) FROM events WHERE content LIKE '%\"act\":\"quarantine_add\"%'";
    let recorded: i64 = conn.query_row(act, [], |r| r.get(0)).unwrap();
    assert_eq!(recorded, 1, "it is in the record");
}

/// I6: a quarantine set that cannot be read is no selector out of force.
#[test]
fn whether_a_selector_is_in_force_fails_when_an_act_cannot_be_read() {
    let p = with_a_large_act();
    let taking = p.with_context(&DEV, Taking::open).unwrap();
    let selector = Selector::run("r").unwrap();
    assert!(holds(&taking, &selector).unwrap());
    lose_payloads(&p);

    let held = holds(&taking, &selector);

    assert!(matches!(held, Err(AdminError::Store(_))), "{held:?}");
}

/// SEC-12, I6: its class cannot be told, so the act is not taken.
#[test]
fn a_quarantine_is_not_taken_while_an_act_of_a_replaced_device_seat_does_not_read() {
    let (p, pin) = with_an_unread_act_of_a_replaced_seat();

    let (code, out, err) = p.invoke(&["quarantine", "add", "--range", &pin], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    let (own_writer, _) = pin.split_once(':').unwrap();
    assert!(
        err.starts_with("parinn quarantine add: the payload of "),
        "{err}"
    );
    assert!(!err.contains(own_writer), "of the replaced seat's: {err}");
    assert!(classes(&p).is_empty(), "the node's own seat holds none");
}
