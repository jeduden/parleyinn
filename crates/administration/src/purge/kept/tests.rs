use std::collections::BTreeSet;

use key::random::OsEntropy;
use record::digest::Digest;
use record::id::{Address, RoomId, SeatId, Seq, WriterId};
use serde_json::{Value, json};
use store::StoreError;
use testkit::TempDir;

use super::*;
use crate::act::{Act, Class, ResidualRisk, record};
use crate::home::Home;
use crate::node::Node;
use crate::quarantine::Selector;

/// Every principal act, each with all of its fields set.
fn every_act() -> Vec<Act> {
    let writer = WriterId::parse(&"0".repeat(64)).unwrap();
    let pin = Address::new(writer, Seq::FIRST);
    let selector = Selector::Writer(writer);
    let room = RoomId::derive(&[1; 32], &[0; 16]);

    vec![
        Act::CounterAck {
            through: Some((1, Digest::of(&[b"a"]))),
        },
        Act::ConfigurationAccept {
            digest: Digest::of(&[b"c"]),
            settings: json!({"a.b": 1}),
        },
        Act::RiskAcceptanceRecord {
            risks: BTreeSet::from([ResidualRisk::R1]),
        },
        Act::RiskAcceptanceWithdraw,
        Act::RepositoryBind {
            identity: json!({"repository": "r", "worktree_digest": "d",
                             "replaces_provisional": "p", "repository_provisional": "q"}),
        },
        Act::QuarantineAdd {
            selector: selector.clone(),
            reason: "secret words".to_owned(),
            class: Class::Cut,
            seen: vec![pin],
        },
        Act::QuarantineRelease { selector },
        Act::Purge {
            ranges: vec!["w:1-2".to_owned()],
            scope: Some("run x".to_owned()),
            reason: Some("secret words".to_owned()),
        },
        Act::IngestPath {
            path_digest: Digest::of(&[b"p"]),
        },
        Act::BackupRestore {
            ranges: vec!["w:1-2".to_owned()],
        },
        Act::PinAdd {
            room: "r".to_owned(),
            pin_type: "constraint".to_owned(),
            priority: 1,
            text: "secret words".to_owned(),
        },
        Act::PinEdit {
            pin,
            text: "secret words".to_owned(),
        },
        Act::PinUnpin { pin },
        Act::VerdictUnpin { pin },
        Act::CaptureOff,
        Act::JoinAsk {
            room,
            personal_room_seat: SeatId::derive(&room, &[2; 32]),
        },
        Act::CaptureOn,
    ]
}

fn keys(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

/// ADM-07: what a tombstone keeps of an act is every field it holds but
/// its text.
#[test]
fn an_act_keeps_every_field_but_its_text() {
    for act in every_act() {
        let content = act.content();
        let mut want = keys(&content);
        want.remove("reason");
        want.remove("text");
        want.remove("forgeable");

        let kept = structural(&content);

        assert_eq!(keys(&kept), want, "{}", act.name());
        assert!(!kept.to_string().contains("secret words"), "{}", act.name());
    }
}

#[test]
fn an_accepted_configuration_keeps_its_settings_but_no_pin_text() {
    let act = Act::ConfigurationAccept {
        digest: Digest::of(&[b"c"]),
        settings: json!({"configuration_pin.a.text": "secret words",
                         "configuration_pin.a.priority": 2,
                         "node.deployment_mode": "interactive"}),
    };

    let kept = structural(&act.content());

    assert_eq!(
        kept["settings"],
        json!({"configuration_pin.a.priority": 2, "node.deployment_mode": "interactive"})
    );
}

/// LANE-35: a room id derives from the nonce, so the nonce stays where
/// the title goes.
#[test]
fn a_create_room_act_keeps_its_room_and_nonce_and_drops_its_title() {
    let content = json!({"room": "r", "nonce": "07", "title": "secret words"});

    assert_eq!(structural(&content), json!({"room": "r", "nonce": "07"}));
}

#[test]
fn an_act_holds_text_when_a_field_of_it_is_not_structural() {
    let untitled = json!({"room": "r", "nonce": "07"});
    let titled = json!({"room": "r", "nonce": "07", "title": "secret words"});

    assert!(!holds_text(&untitled));
    assert!(holds_text(&titled));
}

#[test]
fn what_is_no_object_keeps_nothing() {
    assert_eq!(structural(&json!("text")), json!({}));
}

#[test]
fn a_kept_act_reads_back_and_a_damaged_one_does_not() {
    let kept = KeptAct {
        seq: Seq::FIRST,
        provenance: record::event::Provenance::Operator,
        fields: json!({"act": "pin_unpin"}),
    };

    assert_eq!(KeptAct::from_value(&kept.to_value()), Some(kept.clone()));
    for field in ["seq", "provenance", "fields"] {
        let mut value = kept.to_value();
        value.as_object_mut().unwrap().remove(field);
        assert_eq!(KeptAct::from_value(&value), None, "{field}");
    }
}

/// REC-09: content lost from the payload store fails the read of every
/// act, but not the read of those the log itself holds whole.
#[test]
fn the_acts_in_the_log_read_where_the_content_of_a_large_one_is_lost() {
    let dir = TempDir::new().unwrap();
    let home = Home::locate(Some(dir.path().join(".parinn").as_os_str()), None).unwrap();
    home.create().unwrap();
    let mut store = Store::open(&home.store()).unwrap();
    let node = Node::open(&home, &mut store, &mut OsEntropy).unwrap();
    let writer = node.device_writer();
    let large = Act::QuarantineAdd {
        selector: Selector::Writer(writer),
        reason: "x".repeat(9000),
        class: Class::Cut,
        seen: Vec::new(),
    };
    for act in [&large, &Act::CaptureOff] {
        record(&mut store, &node, act, &[], &mut OsEntropy).unwrap();
    }
    std::fs::remove_dir_all(home.root().join("payloads")).unwrap();

    let kept = KeptActs::read(&store, &[writer]).unwrap();
    let all = kept.acts(&store, writer);
    let in_log = kept.acts_in_log(&store, writer).unwrap();

    assert!(
        matches!(all, Err(AdminError::Store(StoreError::Payload { .. }))),
        "{all:?}"
    );
    let contents: Vec<Value> = in_log.into_iter().map(|(_, content)| content).collect();
    assert_eq!(contents, [Act::CaptureOff.content()]);
}
