use record::event::Provenance;
use record::id::Seq;
use serde_json::json;

use super::*;
use crate::purge::kept::KeptAct;

fn seq(n: u64) -> Seq {
    Seq::new(n).unwrap()
}

/// A tombstone over the events 1 to 3 of `writer`, keeping of the second
/// that it named `room`.
fn tombstone(writer: WriterId, room: &str) -> Tombstone {
    Tombstone {
        writer,
        first: seq(1),
        last: seq(3),
        count: 3,
        reason: "purged".to_owned(),
        policy: None,
        commitments: RecordDigest::ZERO,
        acts: vec![KeptAct {
            seq: seq(2),
            provenance: Provenance::Operator,
            fields: json!({"room": room}),
        }],
    }
}

#[test]
fn what_a_tombstone_keeps_of_an_act_is_found_by_the_acts_address_alone() {
    let writer = |n: u8| WriterId::derive(&[n; 32]);
    let purged = Purged(vec![
        (writer(9), tombstone(writer(1), "a")),
        (writer(9), tombstone(writer(2), "b")),
    ]);
    let kept = |n: u8, at: u64| purged.kept(Address::new(writer(n), seq(at)));

    assert_eq!(kept(1, 2), Some(&json!({"room": "a"})));
    assert_eq!(kept(2, 2), Some(&json!({"room": "b"})));
    assert_eq!(kept(1, 1), None, "a purged event that is no act");
    assert_eq!(kept(3, 2), None, "a writer no tombstone names");
}
