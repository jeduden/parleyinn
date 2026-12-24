use administration::purge::{Plan, Tombstone, commitments_digest};
use record::id::{Seq, WriterId};

use super::*;
use crate::purge::tests::counted;
use crate::tests::{DEV, Process, audited};

pub(crate) fn writer() -> WriterId {
    WriterId::derive(&[1; 32])
}

/// The plan of the purge of [`writer`]'s event `n`, under `policy` if
/// any, `copy` when it is a copy's.
pub(crate) fn plan(n: u64, policy: Option<&str>, copy: bool) -> Plan {
    let (writer, seq) = (writer(), Seq::new(n).unwrap());
    let reason = policy.map_or("purged", |_| "retention");

    Plan {
        erase: store::Erase {
            writer,
            first: seq,
            last: seq,
        },
        tombstone: Tombstone {
            writer,
            first: seq,
            last: seq,
            count: 1,
            reason: reason.to_owned(),
            policy: policy.map(str::to_owned),
            commitments: commitments_digest(&[]),
            acts: Vec::new(),
        },
        held: 1,
        copy,
    }
}

/// A finished purge of `plans` that did nothing else.
pub(crate) fn done(plans: Vec<Plan>) -> Done {
    Done {
        act: None,
        tombstones: Vec::new(),
        erased: plans.iter().map(|p| p.held).sum(),
        copies: plans.iter().filter(|p| p.copy).map(|p| p.held).sum(),
        plans,
        prompt_commitments: 0,
        unreferenced: 0,
        unread: 0,
        finished: store::Finished {
            vacuumed: true,
            ..store::Finished::default()
        },
        finish_failure: None,
    }
}

/// The details of the purge entries `done` leaves, `names` behind it and
/// `scope` having selected its ranges.
fn entries(p: &Process, done: &Done, names: &[&str], scope: Option<&str>) -> Vec<String> {
    let behind = Behind {
        reason: "purged",
        by: "principal act",
        names,
        scope,
        counter: None,
    };
    p.with_context(&DEV, |ctx| audit(ctx, done, &behind).unwrap());

    let entries = audited(p).into_iter().filter(|e| e.kind == "purge");
    entries.map(|e| e.detail).collect()
}

#[test]
fn a_range_the_scope_selected_names_it_and_a_copy_s_range_says_it_is_one() {
    let p = Process::new();
    let done = done(vec![plan(1, None, false), plan(5, None, true)]);

    let got = entries(&p, &done, &["w2:9"], Some("writer w1"));

    let w = writer();
    assert_eq!(
        got,
        [
            format!("purge of {w}:1-1 (purged) by principal act w2:9, selected by writer w1"),
            format!("purge of {w}:5-5 (purged) by principal act w2:9, as a copy of a purged event"),
        ]
    );
    assert!(counted(&p, "purge_event_unread").is_empty());
}

/// SEC-31, I6: what a purge erases in no range is audited too, with how
/// many, even where it purged no event.
#[test]
fn what_lies_in_no_range_is_audited_by_its_count_and_unread_events_are_counted() {
    let p = Process::new();
    let done = Done {
        prompt_commitments: 3,
        unreferenced: 2,
        unread: 4,
        ..done(Vec::new())
    };

    let got = entries(&p, &done, &["w2:9"], Some("before 2026-01-01"));

    assert_eq!(
        got,
        [
            "purge of 3 prompt commitments (purged) by principal act w2:9, \
             selected by before 2026-01-01",
            "purge of 2 payload files no event references (purged) by principal act w2:9",
        ]
    );
    let unread = counted(&p, "purge_event_unread");
    assert_eq!(unread.len(), 1);
    assert!(unread[0].starts_with("4 events "), "{unread:?}");
}

#[test]
fn a_person_reads_each_count_a_purge_has_and_none_it_has_not() {
    let whole = done(vec![plan(1, None, false)]);
    assert_eq!(
        said(&whole, "w1:1-1", "w2:3"),
        "purged 1 events of w1:1-1; tombstones w2:3"
    );
    let more = Done {
        copies: 1,
        prompt_commitments: 2,
        unreferenced: 3,
        unread: 4,
        ..whole
    };
    let lines: Vec<String> = said(&more, "r", "t").lines().map(str::to_owned).collect();
    let starts = [
        "purged 1 ",
        "1 of them ",
        "2 prompt ",
        "3 payload ",
        "4 events ",
    ];
    assert_eq!(lines.len(), starts.len());
    for (line, start) in lines.iter().zip(starts) {
        assert!(line.starts_with(start), "{line}");
    }

    let none = Done {
        prompt_commitments: 1,
        ..done(Vec::new())
    };
    assert_eq!(
        said(&none, "", ""),
        "purged no event: the scope holds none left\n1 prompt commitments erased"
    );
}
