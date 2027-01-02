use std::collections::BTreeSet;
use std::mem::MaybeUninit;

use key::KeyError;
use key::key_event::KeyEvent;
use key::random::{Entropy, OsEntropy};
use key::recovery_key::RecoveryKey;
use key::signing::{DeviceKey, SeatKey};
use record::digest::Digest;
use record::event::{EventKind, Provenance};
use record::id::{RoomId, SeatId};
use serde_json::json;
use store::{Store, StoredSeat};
use testkit::TempDir;

use super::*;
use crate::home::Home;
use crate::node::Node;
use crate::node_identity::IdentitySource;

struct Started {
    dir: TempDir,
    home: Home,
    store: Store,
    node: Node,
}

fn started() -> Started {
    let dir = TempDir::new().unwrap();
    let machine = dir.path().join("machine-id");
    std::fs::write(&machine, "first").unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None)
        .unwrap()
        .with_identity(IdentitySource::Files(vec![machine]));
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    Started {
        dir,
        home,
        store,
        node,
    }
}

fn all() -> BTreeSet<ResidualRisk> {
    RESIDUAL_RISKS.into_iter().collect()
}

fn gate() -> Gate {
    Gate {
        terminal: true,
        ..Gate::default()
    }
}

struct Dry;

impl Entropy for Dry {
    fn fill<'b>(&mut self, _buf: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], KeyError> {
        Err(KeyError::Entropy("no entropy".to_owned()))
    }
}

#[test]
fn classes_have_their_names() {
    assert_eq!(Class::Cut.as_str(), "cut");
    assert_eq!(Class::Neutral.as_str(), "neutral");
    assert_eq!(Class::Widening.as_str(), "widening");
}

#[test]
fn each_act_has_its_class_and_an_unnamed_one_is_widening() {
    assert_eq!(class_of("counter_ack"), Class::Neutral);
    assert_eq!(class_of("risk_acceptance_withdraw"), Class::Cut);
    assert_eq!(class_of("configuration_accept"), Class::Widening);
    assert_eq!(class_of("risk_acceptance_record"), Class::Widening);
    assert_eq!(class_of("named_by_no_requirement"), Class::Widening);
    assert_eq!(Act::CounterAck { through: None }.class(), Class::Neutral);
    assert_eq!(Act::RiskAcceptanceWithdraw.class(), Class::Cut);
    assert_eq!(Act::CaptureOff.class(), Class::Widening);
    assert_eq!(Act::CaptureOff.name(), "capture_off");
    assert_eq!(
        Act::CaptureOff.content(),
        json!({"act": "capture_off", "class": "widening", "principal_surface": "cli"})
    );
}

#[test]
fn turning_capture_on_is_a_cut_act_with_no_field_of_its_own() {
    assert_eq!(class_of("capture_on"), Class::Cut);
    assert_eq!(Act::CaptureOn.class(), Class::Cut);
    assert_eq!(Act::CaptureOn.name(), "capture_on");
    assert_eq!(
        Act::CaptureOn.content(),
        json!({"act": "capture_on", "class": "cut", "principal_surface": "cli"})
    );
}

#[test]
fn residual_risks_have_ids_texts_and_parse_back() {
    for risk in RESIDUAL_RISKS {
        assert_eq!(ResidualRisk::parse(risk.id()), Some(risk));
        assert!(
            risk.to_string()
                .starts_with(&format!("{}: the agent ", risk.id()))
        );
        assert!(!risk.text().is_empty());
    }
    assert_eq!(ResidualRisk::parse("R9"), None);
}

#[test]
fn an_acts_content_names_it_its_class_and_its_principal_surface() {
    assert_eq!(
        Act::CounterAck {
            through: Some((7, Digest::ZERO))
        }
        .content(),
        json!({
            "act": "counter_ack",
            "class": "neutral",
            "principal_surface": "cli",
            "audit_entry": 7,
            "audit_hash": Digest::ZERO.to_hex(),
        })
    );
    assert_eq!(
        Act::CounterAck { through: None }.content(),
        json!({"act": "counter_ack", "class": "neutral", "principal_surface": "cli", "audit_entry": null})
    );
    let digest = Digest::of(&[b"config"]);
    assert_eq!(
        Act::ConfigurationAccept {
            digest,
            settings: json!({"recall.max_k": 10}),
        }
        .content(),
        json!({
            "act": "configuration_accept", "class": "widening", "principal_surface": "cli",
            "digest": digest.to_hex(), "settings": {"recall.max_k": 10},
        })
    );
    let risks = [ResidualRisk::R1, ResidualRisk::R8].into();
    assert_eq!(
        Act::RiskAcceptanceRecord { risks }.content(),
        json!({
            "act": "risk_acceptance_record", "class": "widening", "principal_surface": "cli",
            "risks": ["R1", "R8"], "forgeable": FORGEABLE,
        })
    );
    assert_eq!(
        Act::RiskAcceptanceWithdraw.content(),
        json!({"act": "risk_acceptance_withdraw", "class": "cut", "principal_surface": "cli"})
    );
}

/// SEC-12: a cut quarantine names what it had seen, and a widening one,
/// which spares no version, nothing.
#[test]
fn a_quarantine_names_the_versions_it_had_seen_only_as_a_cut_act() {
    let writer = WriterId::derive(&[4; 32]);
    let seen = Address::new(writer, Seq::new(3).unwrap());
    let named = |class| {
        let add = Act::QuarantineAdd {
            selector: crate::quarantine::Selector::Writer(writer),
            reason: String::new(),
            class,
            seen: vec![seen],
        };
        add.content().get("seen").cloned()
    };

    assert_eq!(named(Class::Cut), Some(json!([seen.to_string()])));
    assert_eq!(named(Class::Widening), None);
}

#[test]
fn a_join_ask_names_its_room_the_run_seat_the_role_and_what_it_covers() {
    let room = RoomId::derive(&[1; 32], &[2; 16]);
    let personal_room_seat = SeatId::derive(&room, &[3; 32]);
    let ask = Act::JoinAsk {
        room,
        personal_room_seat,
    };

    assert_eq!(ask.class(), Class::Widening);
    assert_eq!(
        ask.content(),
        json!({
            "act": "join_ask", "class": "widening", "principal_surface": "cli",
            "room": room.to_string(),
            "personal_room_seat": personal_room_seat.to_string(),
            "role": "contributor",
            "covers": "every subagent of the run's harness session, later ones included, \
                       and the branches the room names later by branch links",
        })
    );
}

#[test]
fn record_appends_an_operator_event_to_the_device_seat() {
    let mut s = started();
    let address = record(
        &mut s.store,
        &s.node,
        &Act::CounterAck {
            through: Some((3, Digest::ZERO)),
        },
        &[],
        &mut OsEntropy,
    )
    .unwrap();
    assert_eq!(address.writer, s.node.device_writer());
    let stored = s.store.event(address).unwrap().unwrap();
    assert_eq!(stored.link.header.kind, EventKind::PrincipalAct);
    assert_eq!(stored.link.header.provenance, Provenance::Operator);
    let acts = acts(&s.store, &s.node).unwrap();
    assert_eq!(acts.len(), 1);
    assert_eq!(acts[0].seq, address.seq);
    assert_eq!(acts[0].writer, address.writer);
    assert_eq!(
        (acts[0].name.as_str(), acts[0].class),
        ("counter_ack", Class::Neutral)
    );
    assert_eq!(acknowledged(&acts), Some((3, Digest::ZERO)));
}

#[test]
fn record_fails_when_no_commitment_key_can_be_drawn() {
    let mut s = started();
    let got = record(
        &mut s.store,
        &s.node,
        &Act::RiskAcceptanceWithdraw,
        &[],
        &mut Dry,
    );
    assert!(matches!(got, Err(AdminError::Key(_))), "{got:?}");
}

#[test]
fn the_last_acknowledgement_and_accepted_settings_are_read_from_the_record() {
    let mut s = started();
    let acts0 = acts(&s.store, &s.node).unwrap();
    assert!(acts0.is_empty());
    assert_eq!(acknowledged(&acts0), None);
    assert_eq!(accepted_settings(&acts0), None);
    for act in [
        Act::CounterAck {
            through: Some((1, Digest::ZERO)),
        },
        Act::ConfigurationAccept {
            digest: Digest::ZERO,
            settings: json!({"a": 1}),
        },
        Act::CounterAck {
            through: Some((5, Digest::of(&[b"5"]))),
        },
        Act::ConfigurationAccept {
            digest: Digest::ZERO,
            settings: json!({"b": 2}),
        },
    ] {
        record(&mut s.store, &s.node, &act, &[], &mut OsEntropy).unwrap();
    }
    let acts = acts(&s.store, &s.node).unwrap();
    assert_eq!(acknowledged(&acts), Some((5, Digest::of(&[b"5"]))));
    assert_eq!(accepted_settings(&acts), json!({"b": 2}).as_object());
}

/// REC-09: an act whose content lies in the payload store has the effect
/// of any other.
#[test]
fn an_accepted_configuration_in_the_payload_store_is_read_from_the_record() {
    let mut s = started();
    let text = json!("x".repeat(1000));
    let settings: Map<String, Value> = (1..=9)
        .map(|n| (format!("configuration_pin.slot-{n}.text"), text.clone()))
        .collect();
    let act = Act::ConfigurationAccept {
        digest: Digest::ZERO,
        settings: Value::Object(settings.clone()),
    };

    let at = record(&mut s.store, &s.node, &act, &[], &mut OsEntropy).unwrap();

    assert!(s.store.event(at).unwrap().unwrap().payload.is_some());
    let acts = acts(&s.store, &s.node).unwrap();
    let read = accepted_settings(&acts);
    assert_eq!(read.map(Map::len), Some(9));
    assert!(read == Some(&settings), "a setting's value changed");
}

#[test]
fn the_standing_risk_acceptance_is_the_last_unless_withdrawn() {
    let mut s = started();
    let mut take = |act: Act| {
        record(&mut s.store, &s.node, &act, &[], &mut OsEntropy).unwrap();
        standing_risk_acceptance(&acts(&s.store, &s.node).unwrap())
    };
    take(Act::RiskAcceptanceRecord {
        risks: [ResidualRisk::R2].into(),
    });
    assert_eq!(
        take(Act::RiskAcceptanceRecord { risks: all() }),
        Some(all())
    );
    assert_eq!(take(Act::RiskAcceptanceWithdraw), None);
    assert_eq!(
        take(Act::RiskAcceptanceRecord {
            risks: [ResidualRisk::R3].into(),
        }),
        Some([ResidualRisk::R3].into())
    );
    assert_eq!(standing_risk_acceptance(&[]), None);
}

/// ADM-02: capture is on until the act turning it off, which stands
/// until the act turning it on, whatever other act lies between them.
#[test]
fn capture_is_on_unless_the_later_of_its_two_acts_turned_it_off() {
    let mut s = started();
    let device = s.node.device_writer();
    assert!(capture_is_on(&[]));
    assert!(capture_is_on_in(&s.store, device).unwrap());
    let mut after = |act: &Act| {
        record(&mut s.store, &s.node, act, &[], &mut OsEntropy).unwrap();
        let on = capture_is_on(&acts(&s.store, &s.node).unwrap());
        assert_eq!(capture_is_on_in(&s.store, device).unwrap(), on, "{act:?}");
        on
    };

    assert!(after(&Act::CounterAck { through: None }));
    assert!(!after(&Act::CaptureOff));
    assert!(!after(&Act::RiskAcceptanceWithdraw));
    assert!(!after(&Act::CaptureOff));
    assert!(after(&Act::CaptureOn));
    assert!(after(&Act::CounterAck { through: None }));
    assert!(!after(&Act::CaptureOff));
}

/// REC-09: a payload threshold may send the content of every act to the
/// payload store. The log itself still holds the ones that turn capture
/// off and on whole, so whether it is on reads there, also once the payload
/// store is lost.
#[test]
fn whether_capture_is_on_reads_where_every_act_went_to_the_payload_store() {
    let mut s = started();
    s.store = s.store.with_payload_threshold(1);
    let device = s.node.device_writer();
    for (act, on) in [
        (Act::CaptureOff, false),
        (Act::CaptureOn, true),
        (Act::CaptureOff, false),
    ] {
        record(&mut s.store, &s.node, &act, &[], &mut OsEntropy).unwrap();
        assert_eq!(capture_is_on_in(&s.store, device).unwrap(), on, "{act:?}");
    }

    std::fs::remove_dir_all(s.home.root().join("payloads")).unwrap();

    assert!(acts(&s.store, &s.node).is_err());
    assert!(!capture_is_on_in(&s.store, device).unwrap());
}

/// REC-09: the content of a large act lies in the payload store. Once it
/// is lost there no act reads, but the log itself holds the ones that turn
/// capture off and on whole, so whether it is on still does.
#[test]
fn the_lost_content_of_a_large_act_does_not_hide_whether_capture_is_on() {
    let mut s = started();
    let device = s.node.device_writer();
    let large = Act::PinAdd {
        room: "r".to_owned(),
        pin_type: "constraint".to_owned(),
        priority: 1,
        text: "x".repeat(9000),
    };
    record(&mut s.store, &s.node, &large, &[], &mut OsEntropy).unwrap();
    std::fs::remove_dir_all(s.home.root().join("payloads")).unwrap();
    assert!(acts(&s.store, &s.node).is_err());

    assert!(capture_is_on_in(&s.store, device).unwrap());
    for (act, on) in [(Act::CaptureOff, false), (Act::CaptureOn, true)] {
        record(&mut s.store, &s.node, &act, &[], &mut OsEntropy).unwrap();
        assert_eq!(capture_is_on_in(&s.store, device).unwrap(), on, "{act:?}");
    }
}

/// ADM-06: a device seat's acts decide for it alone, so the ones before
/// a node identity change leave the new seat's capture on.
#[test]
fn capture_off_before_a_node_identity_change_leaves_the_new_device_seat_s_on() {
    let mut s = started();
    let earlier = s.node.device_writer();
    record(&mut s.store, &s.node, &Act::CaptureOff, &[], &mut OsEntropy).unwrap();
    std::fs::write(s.dir.path().join("machine-id"), "second").unwrap();
    s.node = Node::open(&s.home, &mut s.store, &mut OsEntropy).unwrap();
    assert_ne!(s.node.device_writer(), earlier);

    assert!(capture_is_on_in(&s.store, s.node.device_writer()).unwrap());
    assert!(!capture_is_on_in(&s.store, earlier).unwrap());
}

#[test]
fn a_content_that_names_no_act_is_none() {
    let writer = WriterId::parse(&"0".repeat(64)).unwrap();
    let held = [json!({}), json!({"act": 1}), Act::CaptureOff.content()];

    let read = recorded(writer, held.map(|content| (Seq::FIRST, content)).into());

    let named: Vec<_> = read.iter().map(|act| act.name.as_str()).collect();
    assert_eq!(named, ["capture_off"]);
}

#[test]
fn no_run_leaves_no_risk_open_and_any_run_leaves_every_risk_open() {
    let mut s = started();
    assert_eq!(open_residual_risks(&s.store).unwrap(), OpenRisks::default());
    let seat = s
        .node
        .certify_ingest_seat(&s.home, &mut s.store, &mut OsEntropy)
        .unwrap();
    let open = open_residual_risks(&s.store).unwrap();
    assert_eq!(open.risks, all());
    assert_eq!(open.runs, [seat.writer]);
}

/// Only this node's device seats hold its principal's acts (OWN-02, I8).
#[test]
fn an_act_is_recorded_in_no_writer_but_one_of_this_node_s_device_seats() {
    let mut s = started();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let run = s
        .node
        .certify_run_seat(&mut s.store, &key, &mut OsEntropy)
        .unwrap();
    let created = s
        .node
        .create_room(&s.home, &mut s.store, "release", &mut OsEntropy)
        .unwrap();
    let act = Act::CaptureOff;

    for writer in [run.writer, WriterId::derive(&[9; 32])] {
        let before = s.store.head(writer).unwrap();
        let refused = record_in(&mut s.store, &s.node, writer, &act, &[], &mut OsEntropy);
        assert!(matches!(refused, Err(AdminError::Node(_))), "{refused:?}");
        assert_eq!(s.store.head(writer).unwrap(), before);
    }
    for writer in [s.node.device_writer(), created.writer] {
        let at = record_in(&mut s.store, &s.node, writer, &act, &[], &mut OsEntropy).unwrap();
        assert_eq!(
            (at.writer, Some(at.seq)),
            (writer, s.store.head(writer).unwrap())
        );
    }
}

#[test]
fn a_run_that_joined_a_room_leaves_its_risks_open_once() {
    let mut s = started();
    let key = || SeatKey::mint(&mut OsEntropy).unwrap();
    let run = s
        .node
        .certify_run_seat(&mut s.store, &key(), &mut OsEntropy)
        .unwrap();
    let created = s
        .node
        .create_room(&s.home, &mut s.store, "release", &mut OsEntropy)
        .unwrap();
    let act = Act::JoinAsk {
        room: created.room,
        personal_room_seat: run.seat,
    };
    let address = record_in(
        &mut s.store,
        &s.node,
        created.writer,
        &act,
        &[],
        &mut OsEntropy,
    )
    .unwrap();
    let ask = join::ask_at(&s.store, s.node.this(), address)
        .unwrap()
        .unwrap();
    let writer = run.writer;
    join::record(&mut s.store, &s.node, &key(), writer, &ask, &mut OsEntropy).unwrap();

    let open = open_residual_risks(&s.store).unwrap();

    assert_eq!(open.runs, [writer]);
    assert_eq!(open.risks, all());
}

/// A seat of `kind` in `room` that `device` certified.
fn seat_of(device: &DeviceKey, room: RoomId, kind: SeatKind) -> StoredSeat {
    let seat = SeatKey::mint(&mut OsEntropy).unwrap();
    let cert = SeatCertificate::issue(device, &seat, room, kind, false).unwrap();

    StoredSeat {
        writer: cert.writer_id(),
        seat: cert.seat_id(),
        room,
        certificate: cert.to_value(),
    }
}

/// OWN-22: every run held here leaves every risk open, also one that
/// another node's device seat shows to be that node's.
#[test]
fn a_run_another_node_s_key_certified_leaves_every_risk_open_here_too() {
    let mut s = started();
    let other = DeviceKey::mint(&mut OsEntropy).unwrap();
    let recovery = RecoveryKey::mint(&mut OsEntropy).unwrap();
    let room = RoomId::derive(&[9; 32], &[9; 16]);
    let device = seat_of(&other, room, SeatKind::Device);
    let minted = NewEvent {
        kind: EventKind::KeyEvent,
        provenance: Provenance::Structural,
        content: KeyEvent::minted(&other, recovery.public())
            .unwrap()
            .to_value(),
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    s.store
        .add_seat_and_append(&device, device.writer, &[minted])
        .unwrap();
    let run = seat_of(&other, room, SeatKind::Run);
    s.store.add_seat(&run).unwrap();

    let open = open_residual_risks(&s.store).unwrap();

    assert_eq!((open.risks, open.runs), (all(), vec![run.writer]));
}

#[test]
fn every_act_refuses_without_a_terminal_first() {
    let no_terminal = Gate {
        authenticator_required: true,
        ..Gate::default()
    };
    for act in [
        Act::CounterAck { through: None },
        Act::RiskAcceptanceWithdraw,
    ] {
        assert_eq!(permit(&act, &no_terminal), Err(Refusal::NoTerminal));
    }
}

#[test]
fn cut_and_neutral_acts_need_nothing_more() {
    let strict = Gate {
        terminal: true,
        authenticator_required: true,
        managed_policy_failed: true,
        risk_acceptance_forbidden: true,
        open: OpenRisks {
            risks: all(),
            runs: Vec::new(),
            unreadable_joins: 0,
        },
        standing: None,
    };
    assert_eq!(permit(&Act::CounterAck { through: None }, &strict), Ok(()));
    assert_eq!(permit(&Act::RiskAcceptanceWithdraw, &strict), Ok(()));
}

fn accept() -> Act {
    Act::ConfigurationAccept {
        digest: Digest::ZERO,
        settings: json!({}),
    }
}

#[test]
fn a_widening_act_needs_no_more_than_a_terminal_while_no_risk_is_open() {
    assert_eq!(permit(&accept(), &gate()), Ok(()));
}

#[test]
fn a_widening_act_is_refused_while_managed_policy_fails_or_needs_an_authenticator() {
    let failed = Gate {
        managed_policy_failed: true,
        ..gate()
    };
    assert_eq!(
        permit(&accept(), &failed),
        Err(Refusal::ManagedPolicyInvalid)
    );
    let authenticator = Gate {
        authenticator_required: true,
        ..gate()
    };
    assert_eq!(
        permit(&accept(), &authenticator),
        Err(Refusal::AuthenticatorRequired)
    );
    let record = Act::RiskAcceptanceRecord { risks: all() };
    assert_eq!(
        permit(&record, &authenticator),
        Err(Refusal::AuthenticatorRequired)
    );
}

#[test]
fn a_widening_act_is_refused_while_a_risk_is_open_that_no_acceptance_names() {
    let writer = WriterId::parse(&"ab".repeat(32)).unwrap();
    let open = OpenRisks {
        risks: all(),
        runs: vec![writer],
        unreadable_joins: 0,
    };
    let refused = Gate {
        open: open.clone(),
        standing: Some([ResidualRisk::R1].into()),
        ..gate()
    };
    let Err(Refusal::OpenRisks { risks, runs }) = permit(&accept(), &refused) else {
        panic!("want a refusal naming the open risks");
    };
    assert_eq!(risks.len(), 7);
    assert!(!risks.contains(&ResidualRisk::R1));
    assert_eq!(runs, [writer]);
    let accepted = Gate {
        open,
        standing: Some(all()),
        ..gate()
    };
    assert_eq!(permit(&accept(), &accepted), Ok(()));
}

#[test]
fn a_risk_acceptance_is_exempt_from_open_risks_but_not_from_a_forbidding_policy() {
    let open = Gate {
        open: OpenRisks {
            risks: all(),
            runs: Vec::new(),
            unreadable_joins: 0,
        },
        ..gate()
    };
    let record = Act::RiskAcceptanceRecord { risks: all() };
    assert_eq!(permit(&record, &open), Ok(()));
    let forbidden = Gate {
        risk_acceptance_forbidden: true,
        ..open
    };
    assert_eq!(
        permit(&record, &forbidden),
        Err(Refusal::RiskAcceptanceForbidden)
    );
}

#[test]
fn each_refusal_says_why_and_has_a_fixed_detail() {
    let writer = WriterId::parse(&"cd".repeat(32)).unwrap();
    let open = Refusal::OpenRisks {
        risks: [ResidualRisk::R7].into(),
        runs: vec![writer],
    };
    let text = open.to_string();
    assert!(
        text.contains("  R7: the agent confirms widening acts at a terminal"),
        "{text}"
    );
    assert!(text.ends_with(&writer.to_string()), "{text}");
    for (refusal, says, detail) in [
        (
            Refusal::NoTerminal,
            "needs a terminal",
            "refused: no terminal on standard input and output",
        ),
        (
            Refusal::AuthenticatorRequired,
            "authenticator is required",
            "refused: an authenticator is required",
        ),
        (
            Refusal::ManagedPolicyInvalid,
            "managed policy is invalid",
            "refused: managed policy is invalid",
        ),
        (
            Refusal::RiskAcceptanceForbidden,
            "forbids risk acceptance",
            "refused: managed policy forbids risk acceptance",
        ),
        (
            open,
            "OWN-22",
            "refused: residual risks open with no risk acceptance",
        ),
    ] {
        assert!(refusal.to_string().contains(says), "{refusal}");
        assert_eq!(refusal.detail(), detail);
    }
}

#[test]
fn a_repository_bind_is_a_widening_act_that_records_the_identity_it_names() {
    let act = Act::RepositoryBind {
        identity: json!({"repository": "1".repeat(40)}),
    };

    assert_eq!(act.name(), "repository_bind");
    assert_eq!(act.class(), Class::Widening);
    assert_eq!(
        act.content(),
        json!({
            "act": "repository_bind", "class": "widening", "principal_surface": "cli",
            "repository": "1".repeat(40),
        })
    );
    let provisional = Act::RepositoryBind {
        identity: json!({"repository_provisional": "ab"}),
    };
    assert_eq!(provisional.content()["repository_provisional"], "ab");
}

/// A quarantine of `selector` taken as an act of `class`.
fn quarantine_add(selector: &Selector, class: Class) -> Act {
    Act::QuarantineAdd {
        selector: selector.clone(),
        reason: "suspect content".to_owned(),
        class,
        seen: Vec::new(),
    }
}

#[test]
fn a_quarantine_has_the_class_it_is_taken_as_and_is_widening_by_its_name_alone() {
    let selector = Selector::run("session-1").unwrap();

    assert_eq!(class_of("quarantine_add"), Class::Widening);
    for (class, name) in [(Class::Cut, "cut"), (Class::Widening, "widening")] {
        let add = quarantine_add(&selector, class);

        assert_eq!((add.name(), add.class()), ("quarantine_add", class));
        let mut content = json!({
            "act": "quarantine_add", "class": name, "principal_surface": "cli",
            "selector": selector.to_value(), "reason": "suspect content",
        });
        // What a cut one had seen, as it spares each later version.
        if class == Class::Cut {
            content["seen"] = json!([]);
        }
        assert_eq!(add.content(), content);
    }
}

#[test]
fn a_quarantine_s_release_and_a_purge_are_widening() {
    let selector = Selector::run("session-1").unwrap();
    let release = Act::QuarantineRelease {
        selector: selector.clone(),
    };
    let purge = Act::Purge {
        ranges: vec!["w:1-2".to_owned()],
        scope: None,
        reason: Some("a secret".to_owned()),
    };

    assert_eq!(class_of("quarantine_release"), Class::Widening);
    assert_eq!(class_of("purge"), Class::Widening);
    assert_eq!(release.class(), Class::Widening);
    assert_eq!((purge.name(), purge.class()), ("purge", Class::Widening));
    assert_eq!(release.content()["selector"], selector.to_value());
    assert_eq!(purge.content()["ranges"], json!(["w:1-2"]));
    assert_eq!(purge.content()["reason"], "a secret");
    let silent = Act::Purge {
        ranges: vec![],
        scope: None,
        reason: None,
    };
    assert!(silent.content().get("reason").is_none());
}

/// SEC-12, OWN-11: only an act taken as widening removes anything from a
/// restore block, so a quarantine whose content does not say it was one
/// counts as cut.
#[test]
fn a_recorded_quarantine_is_widening_only_when_its_content_says_so() {
    let mut s = started();
    let added = |class: Value| NewEvent {
        kind: EventKind::PrincipalAct,
        provenance: Provenance::Operator,
        content: json!({"act": "quarantine_add", "class": class}),
        commitment_key: CommitmentKey::from_bytes([7; 32]),
        transcript_timestamp: None,
    };
    let classes = ["widening", "cut", "neutral"].map(|c| added(json!(c)));
    let writer = s.node.device_writer();
    s.store.append(writer, &classes).unwrap();
    s.store.append(writer, &[added(json!(null))]).unwrap();

    let read = acts(&s.store, &s.node).unwrap();

    assert_eq!(
        read.iter().map(|a| a.class).collect::<Vec<_>>(),
        [Class::Widening, Class::Cut, Class::Cut, Class::Cut]
    );
}

#[test]
fn a_cut_quarantine_needs_a_terminal_alone_and_a_widening_one_the_risk_acceptance_too() {
    let selector = Selector::flag("instruction_like").unwrap();
    let purge = Act::Purge {
        ranges: vec![],
        scope: None,
        reason: None,
    };
    let open = Gate {
        open: OpenRisks {
            risks: all(),
            runs: vec![],
            unreadable_joins: 0,
        },
        ..gate()
    };

    assert_eq!(
        permit(&quarantine_add(&selector, Class::Cut), &open),
        Ok(())
    );
    for act in [quarantine_add(&selector, Class::Widening), purge] {
        assert!(matches!(
            permit(&act, &open),
            Err(Refusal::OpenRisks { .. })
        ));
    }
}

#[test]
fn the_acts_of_an_earlier_device_seat_are_read_by_its_writer() {
    let mut s = started();
    let earlier = s.node.device_writer();
    record(&mut s.store, &s.node, &Act::CaptureOff, &[], &mut OsEntropy).unwrap();
    std::fs::write(s.dir.path().join("machine-id"), "second").unwrap();
    s.node = Node::open(&s.home, &mut s.store, &mut OsEntropy).unwrap();
    let devices = quarantine::device_writers(&s.store, s.node.personal_room()).unwrap();
    let kept = KeptActs::read(&s.store, &devices).unwrap();

    let read = acts_in(&s.store, &kept, earlier).unwrap();

    let named: Vec<_> = read.iter().map(|a| (a.writer, a.name.as_str())).collect();
    assert_eq!(named, [(earlier, "capture_off")]);
    assert!(acts(&s.store, &s.node).unwrap().is_empty());
}

#[test]
fn an_ingest_of_a_named_path_is_a_widening_act_that_names_the_path_by_digest() {
    let digest = Digest::of(&[b"/tmp/elsewhere.jsonl"]);
    let act = Act::IngestPath {
        path_digest: digest,
    };

    assert_eq!(act.name(), "ingest_path");
    assert_eq!(act.class(), Class::Widening);
    assert_eq!(
        act.content(),
        json!({
            "act": "ingest_path", "class": "widening", "principal_surface": "cli",
            "path_digest": digest.to_hex(),
        })
    );
}

#[test]
fn a_backup_restore_is_a_widening_act_that_names_the_ranges_it_reinstates() {
    let act = Act::BackupRestore {
        ranges: vec!["w:1-2".to_owned(), "v:3-9".to_owned()],
    };

    assert_eq!(act.name(), "backup_restore");
    assert_eq!(act.class(), Class::Widening);
    assert_eq!(
        act.content(),
        json!({
            "act": "backup_restore", "class": "widening", "principal_surface": "cli",
            "ranges": ["w:1-2", "v:3-9"],
        })
    );
}

fn pin_add() -> Act {
    Act::PinAdd {
        room: "r".to_owned(),
        pin_type: "constraint".to_owned(),
        priority: 2,
        text: "Never push directly to main".to_owned(),
    }
}

#[test]
fn a_pin_add_is_a_widening_act_with_its_text_verbatim() {
    let act = pin_add();

    assert_eq!(act.name(), "pin_add");
    assert_eq!(act.class(), Class::Widening);
    let content = act.content();
    assert_eq!(content["text"], "Never push directly to main");
    assert_eq!(content["pin_type"], "constraint");
    assert_eq!(content["priority"], 2);
    assert_eq!(content["room"], "r");
}

#[test]
fn a_recorded_pin_add_reads_back_as_a_qualifying_pin() {
    let mut s = started();
    record(&mut s.store, &s.node, &pin_add(), &[], &mut OsEntropy).unwrap();
    let acts = acts(&s.store, &s.node).unwrap();

    let qualifying = crate::pin::qualifying(&s.store, &s.node, &acts).unwrap();

    assert_eq!(qualifying.len(), 1);
    assert_eq!(*qualifying, *crate::pin::pins(&acts));
}

#[test]
fn a_recorded_pin_candidate_reads_back_untrusted_beside_no_pin() {
    use record::commitment::CommitmentKey;
    use store::NewEvent;

    let mut s = started();
    let candidate = |content: serde_json::Value| NewEvent {
        kind: EventKind::PinCandidate,
        provenance: Provenance::Assistant,
        content,
        commitment_key: CommitmentKey::from_bytes([7; 32]),
        transcript_timestamp: None,
    };
    let unreadable = [
        candidate(json!({"text": "no type"})),
        candidate(json!({"pin_type": "fact"})),
    ];
    let writer = s.node.device_writer();
    s.store
        .append(
            writer,
            &[
                candidate(
                    json!({"text": "Always run tests", "pin_type": "constraint", "run": "s1"}),
                ),
                unreadable[0].clone(),
                unreadable[1].clone(),
            ],
        )
        .unwrap();

    let found = crate::pin::candidates(&s.store, writer).unwrap();

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "Always run tests");
    assert_eq!(found[0].pin_type, "constraint");
    assert_eq!(found[0].run.as_deref(), Some("s1"));
    assert!(crate::pin::pins(&acts(&s.store, &s.node).unwrap()).is_empty());
}

#[test]
fn a_pin_edit_and_an_unpin_are_widening_acts_naming_the_pin_s_address() {
    let writer = record::id::WriterId::derive(&[1; 32]);
    let pin = Address::new(writer, Seq::new(3).unwrap());
    let edit = Act::PinEdit {
        pin,
        text: "Never push".to_owned(),
    };
    let unpin = Act::PinUnpin { pin };

    assert_eq!((edit.name(), edit.class()), ("pin_edit", Class::Widening));
    assert_eq!(
        (unpin.name(), unpin.class()),
        ("pin_unpin", Class::Widening)
    );
    assert_eq!(edit.content()["pin"], pin.to_string());
    assert_eq!(edit.content()["text"], "Never push");
    assert_eq!(unpin.content()["pin"], pin.to_string());
    assert!(unpin.content().get("text").is_none());
    let verdict = Act::VerdictUnpin { pin };
    assert_eq!(
        (verdict.name(), verdict.class()),
        ("verdict_unpin", Class::Neutral)
    );
    assert_eq!(class_of("verdict_unpin"), Class::Neutral);
    assert_eq!(verdict.content()["class"], "neutral");
    assert_eq!(verdict.content()["pin"], pin.to_string());
}
