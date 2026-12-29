use administration::purge::{Plan, Tombstone, commitments_digest};
use record::id::{Seq, WriterId};

use super::*;
use crate::purge::tests::counted;
use crate::tests::{DEV, Process, audited};

pub(crate) fn writer() -> WriterId {
    WriterId::derive(&[1; 32])
}

/// The address of [`writer`]'s event `n`.
fn at(n: u64) -> Address {
    Address::new(writer(), Seq::new(n).unwrap())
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
        possible_copies: Vec::new(),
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

/// A purge act.
fn act() -> Act {
    Act::Purge {
        ranges: Vec::new(),
        scope: None,
        reason: None,
    }
}

#[test]
fn a_purge_owes_an_entry_for_each_range_a_copy_s_too_and_each_count() {
    let w = writer();
    let scope = Some("before 2026-01-01".to_owned());
    let beside = Beside {
        prompt_commitments: 3,
        unreferenced: 2,
    };
    let entry = audit_outbox::owing(OP, &act());

    let got = owed(
        &act(),
        scope.as_deref(),
        &[plan(1, None, false), plan(5, None, true)],
        beside,
    );

    let expected = [
        Owing {
            range: Some(format!("{w}:1-1")),
            selected: scope.clone(),
            ..entry.clone()
        },
        Owing {
            range: Some(format!("{w}:5-5")),
            copy: true,
            selected: Some("before 2026-01-01".to_owned()),
            ..entry.clone()
        },
        Owing {
            detail: "prompt commitments".to_owned(),
            count: Some(3),
            selected: scope,
            ..entry.clone()
        },
        Owing {
            detail: "payload files no event references".to_owned(),
            count: Some(2),
            ..entry
        },
    ];
    assert_eq!(got, expected);
}

/// OPS-07: another command may take what was planned first, and the act
/// is noted all the same.
#[test]
fn a_purge_that_erased_nothing_owes_the_entry_of_any_act() {
    let got = owed(&act(), Some("run r-1"), &[], Beside::default());

    assert_eq!(got, [audit_outbox::owing(OP, &act())]);
}

/// ADM-07, SEC-31: a retention purge has no act, so its entries name its
/// policies, what lies in no range by its count.
#[test]
fn a_retention_purge_s_ranges_name_their_policy_and_its_counts_every_one() {
    let policies = ["retention_policy.*.web", "retention_policy.*.user"].map(str::to_owned);
    let plans = [plan(1, Some(&policies[0]), false), plan(5, None, true)];
    let beside = Beside {
        prompt_commitments: 3,
        unreferenced: 2,
    };

    let got = owed_by_policies(&plans, beside, &policies);

    let w = writer();
    let counted = |count, what: &str| Owing {
        operation: OP.to_owned(),
        detail: what.to_owned(),
        range: None,
        count: Some(count),
        selected: None,
        copy: false,
        policies: policies.to_vec(),
    };
    let range = |range: String, copy, policies: &[String]| Owing {
        range: Some(range),
        copy,
        count: None,
        policies: policies.to_vec(),
        ..counted(0, "content purged")
    };
    let expected = [
        range(format!("{w}:1-1"), false, &policies[..1]),
        range(format!("{w}:5-5"), true, &policies),
        counted(3, "prompt commitments"),
        counted(2, "payload files no event references"),
    ];
    assert_eq!(got, expected);
    assert_eq!(owed_by_policies(&[], Beside::default(), &policies), []);
}

#[test]
fn what_a_purge_left_is_audited_and_counted_and_nothing_when_it_left_nothing() {
    let p = Process::new();
    let nothing = done(vec![plan(1, None, false)]);
    let left = Done {
        unread: 4,
        possible_copies: vec![at(7)],
        ..done(Vec::new())
    };

    p.with_context(&DEV, |ctx| audit_left(ctx, &nothing));
    assert!(audited(&p).is_empty());
    p.with_context(&DEV, |ctx| audit_left(ctx, &left));

    let unread = counted(&p, "purge_event_unread");
    assert_eq!(unread.len(), 1);
    assert!(unread[0].starts_with("4 events "), "{unread:?}");
    let kept = counted(&p, "possible_copy_of_purged_kept");
    assert_eq!(kept.len(), 1);
    assert!(kept[0].ends_with(&format!(", at {}", at(7))), "{kept:?}");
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
        possible_copies: (1..=5).map(at).collect(),
        ..whole
    };
    let lines: Vec<String> = said(&more, "r", "t").lines().map(str::to_owned).collect();
    let starts = [
        "purged 1 ",
        "1 of them ",
        "2 prompt ",
        "3 payload ",
        "4 events ",
        "kept 5 events ",
    ];
    assert_eq!(lines.len(), starts.len());
    for (line, start) in lines.iter().zip(starts) {
        assert!(line.starts_with(start), "{line}");
    }

    let (w, last) = (writer(), lines.last().unwrap());
    assert!(last.contains(&format!(": {w}:1-1, {w}:2-2, ")), "{last}");

    let none = Done {
        prompt_commitments: 1,
        ..done(Vec::new())
    };
    assert_eq!(
        said(&none, "", ""),
        "purged no event: the scope holds none left\n1 prompt commitments erased"
    );
}

/// I6: no address is left out in silence, however many there are.
#[test]
fn a_person_is_sent_to_the_audit_log_for_the_ranges_not_shown() {
    let shown = u64::try_from(SHOWN).unwrap();
    let kept = |n: u64| {
        let possible_copies = (1..=n).map(at).collect();
        possible_said(&Done {
            possible_copies,
            ..done(Vec::new())
        })
    };

    assert_eq!(kept(0), None);
    let all = kept(shown).unwrap();
    assert!(all.ends_with(&format!(":{shown}-{shown}")), "{all}");
    let more = kept(shown + 2).unwrap();
    assert!(
        more.ends_with(" and 2 more, each named in the audit log"),
        "{more}"
    );
}
