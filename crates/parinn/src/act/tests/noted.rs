//! What the audit log holds of each principal act: its note once the act
//! is recorded, and the act named when the log takes no note (OPS-07).

use std::collections::BTreeSet;
use std::path::PathBuf;

use administration::act::Act;
use administration::quarantine::Selector;
use record::digest::Digest;
use record::id::{Address, RoomId, SeatId, Seq, WriterId};

use super::*;
use crate::audit_outbox::what_it_did;
use crate::tests::break_the_audit_log;

/// The operation and detail of each principal act `p`'s audit log notes.
pub(super) fn notes(p: &Process) -> Vec<(String, String)> {
    let acts = audited(p)
        .into_iter()
        .filter(|e| e.kind == audit::entry::PRINCIPAL_ACT);

    acts.map(|e| {
        assert_eq!(e.counter, None, "a note feeds no counter");
        (e.operation, e.detail)
    })
    .collect()
}

fn note(operation: &str, detail: &str) -> (String, String) {
    (operation.to_owned(), detail.to_owned())
}

/// A transcript outside every transcript root.
fn outside(p: &Process) -> PathBuf {
    let path = p.dir.path().join("elsewhere.jsonl");
    std::fs::write(&path, "a\n").unwrap();
    path
}

#[test]
fn an_accepted_configuration_and_a_risk_acceptance_are_noted_in_the_audit_log() {
    let p = with_a_run();
    for args in [
        ["risk-acceptance", "record"],
        ["risk-acceptance", "withdraw"],
    ] {
        assert_eq!(p.invoke(&args, &DEV).0, EXIT_OK);
    }
    assert_eq!(p.invoke(&["risk-acceptance", "record"], &DEV).0, EXIT_OK);
    p.configure("node.deployment_mode = 'interactive'\n");
    assert_eq!(p.invoke(&["configuration", "accept"], &DEV).0, EXIT_OK);

    let expected = [
        note("risk-acceptance record", "residual risks accepted"),
        note("risk-acceptance withdraw", "risk acceptance withdrawn"),
        note("risk-acceptance record", "residual risks accepted"),
        note("configuration accept", "configuration accepted"),
    ];
    assert_eq!(notes(&p), expected);
}

#[test]
fn capture_off_and_on_and_a_path_named_for_ingest_are_noted_without_the_path() {
    let p = Process::new();
    let path = outside(&p).display().to_string();
    assert_eq!(p.invoke(&["ingest", "--path", &path], &DEV).0, EXIT_OK);
    assert_eq!(
        p.invoke(&["risk-acceptance", "record"], &DEV).0,
        EXIT_OK,
        "the ingested run leaves risks open"
    );
    for args in [&["uninstall"][..], &["capture", "on"], &["capture", "on"]] {
        assert_eq!(p.invoke(args, &DEV).0, EXIT_OK, "{args:?}");
    }

    let expected = [
        note("ingest", "transcript path named"),
        note("risk-acceptance record", "residual risks accepted"),
        note("uninstall", "capture turned off"),
        note("capture on", "capture turned on"),
    ];
    assert_eq!(notes(&p), expected);
}

#[test]
fn an_act_that_is_refused_or_not_needed_is_not_noted() {
    let p = with_a_run();
    p.configure("node.deployment_mode = 'interactive'\n");

    let refused = p.invoke(&["configuration", "accept"], &DEV);
    let needless = p.invoke(&["risk-acceptance", "withdraw"], &DEV);

    assert_eq!((refused.0, needless.0), (EXIT_FAILURE, EXIT_OK));
    assert_eq!(notes(&p), []);
}

/// The act stands, so the failure names it.
#[test]
fn an_act_the_audit_log_takes_no_note_of_fails_its_verb_naming_the_act() {
    let p = with_a_run();
    let path = outside(&p).display().to_string();
    assert_eq!(p.invoke(&["risk-acceptance", "record"], &DEV).0, EXIT_OK);
    assert_eq!(p.invoke(&["uninstall"], &DEV).0, EXIT_OK);
    p.configure("node.deployment_mode = 'interactive'\n");
    break_the_audit_log(&p);

    for (args, op) in [
        (&["capture", "on"][..], "capture on"),
        (&["configuration", "accept"], "configuration accept"),
        (&["ingest", "--path", &path], "ingest"),
        (&["risk-acceptance", "record"], "risk-acceptance record"),
        (&["risk-acceptance", "withdraw"], "risk-acceptance withdraw"),
    ] {
        let before = recorded(&p).len();

        let (code, out, err) = p.invoke(args, &DEV);

        assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""), "{op}");
        let said = format!("parinn {op}: the act is recorded at ");
        assert!(err.starts_with(&said), "{err}");
        assert!(
            err.contains(", but the audit log took no note of it: "),
            "{err}"
        );
        assert_eq!(recorded(&p).len(), before + 1, "{op}: the act stands");
    }
}

/// The acceptance stands, so the pins it declares are pinned with it:
/// accepting again would not pin one that was pinned before (ADM-04).
#[test]
fn an_acceptance_the_audit_log_takes_no_note_of_still_adds_every_pin_it_declares() {
    let p = Process::new();
    assert_eq!(p.invoke(&["counter", "ack"], &DEV).0, EXIT_OK);
    p.configure(
        "[configuration_pin.a]\ntext = \"Run the tests\"\n\
         [configuration_pin.b]\ntext = \"Ask first\"\n",
    );
    break_the_audit_log(&p);

    let (code, out, err) = p.invoke(&["configuration", "accept"], &DEV);

    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert_eq!(err.lines().count(), 3, "each act is named: {err}");
    let acts = recorded(&p);
    let names: Vec<&str> = acts.iter().filter_map(|a| a["act"].as_str()).collect();
    let expected = ["counter_ack", "configuration_accept", "pin_add", "pin_add"];
    assert_eq!(names, expected);
}

#[test]
fn an_uninstall_the_audit_log_takes_no_note_of_still_removes_the_registrations() {
    let p = Process::new();
    assert_eq!(p.invoke(&["install", "--yes"], &DEV).0, EXIT_OK);
    assert_eq!(p.invoke(&["counter", "ack"], &DEV).0, EXIT_OK);
    break_the_audit_log(&p);

    let (code, out, err) = p.invoke(&["uninstall"], &DEV);

    assert_eq!(code, EXIT_FAILURE);
    assert!(err.contains("the act is recorded at "), "{err}");
    assert!(out.contains(": removed\n"), "{out}");
    let settings = p.dir.path().join(".claude").join("settings.json");
    let settings = std::fs::read_to_string(settings).unwrap();
    assert!(!settings.contains("parinn hook"), "{settings}");
}

#[test]
fn what_each_act_did_is_said_in_fixed_text() {
    let selector = Selector::Run("r-1".into());
    let pin = Address::new(WriterId::derive(&[7; 32]), Seq::FIRST);
    let digest = Digest::ZERO;
    let kinds = [
        (Act::CounterAck { through: None }, "counters acknowledged"),
        (
            Act::ConfigurationAccept {
                digest,
                settings: Value::Null,
            },
            "configuration accepted",
        ),
        (
            Act::RiskAcceptanceRecord {
                risks: BTreeSet::new(),
            },
            "residual risks accepted",
        ),
        (Act::RiskAcceptanceWithdraw, "risk acceptance withdrawn"),
        (
            Act::RepositoryBind {
                identity: Value::Null,
            },
            "repository identity bound",
        ),
        (
            Act::QuarantineAdd {
                selector: selector.clone(),
                reason: "secret".into(),
                class: administration::act::Class::Cut,
                seen: Vec::new(),
            },
            "quarantine added",
        ),
        (Act::QuarantineRelease { selector }, "quarantine released"),
        (
            Act::Purge {
                ranges: vec![],
                scope: None,
                reason: None,
            },
            "content purged",
        ),
        (
            Act::BackupRestore {
                ranges: vec!["secret".into()],
            },
            "backup restore made",
        ),
        (
            Act::IngestPath {
                path_digest: digest,
            },
            "transcript path named",
        ),
        (
            Act::PinAdd {
                room: "r".into(),
                pin_type: "constraint".into(),
                priority: 1,
                text: "secret".into(),
            },
            "pin added",
        ),
        (
            Act::PinEdit {
                pin,
                text: "secret".into(),
            },
            "pin edited",
        ),
        (Act::PinUnpin { pin }, "pin unpinned"),
        (Act::VerdictUnpin { pin }, "pin unpinned"),
        (Act::CaptureOff, "capture turned off"),
        (Act::CaptureOn, "capture turned on"),
    ];

    for (act, text) in kinds {
        assert_eq!(what_it_did(&act), text);
    }
}

#[test]
fn an_ask_for_a_run_s_join_is_said_in_fixed_text() {
    let room = RoomId::derive(&[1; 32], &[0; 16]);
    let ask = Act::JoinAsk {
        room,
        personal_room_seat: SeatId::derive(&room, &[2; 32]),
    };

    assert_eq!(what_it_did(&ask), "join of a run asked for");
}
