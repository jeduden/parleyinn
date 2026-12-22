use super::*;
use std::collections::BTreeMap;

use crate::result_receipt::make::{self, CheckOnTree, Inputs as Made};
use crate::result_receipt::receipt::{Body, test_device};

const LIST: &[u8] = b"fmt|cargo fmt\nlint|cargo clippy\n";
const COMMIT: &str = "1111111111111111111111111111111111111111";
const TREE: &str = "2222222222222222222222222222222222222222";

fn exe() -> Digest {
    Digest::of(&[b"parinn"])
}

fn list() -> ListOfChecks {
    ListOfChecks::parse(LIST).unwrap()
}

/// A receipt of both checks, passing and unbound, as `make` signs it.
fn made(follows: Option<&[u8]>) -> Receipt {
    let list = list();
    let found: BTreeMap<String, CheckOnTree> = [("fmt", 4), ("lint", 6)]
        .into_iter()
        .map(|(name, seq)| {
            let c = crate::result_receipt::make::tests::on_tree(seq, true, None);
            (name.to_owned(), c)
        })
        .collect();
    make::make(
        &test_device(),
        &Made {
            list: &list,
            commit: COMMIT,
            tree: TREE,
            found: &found,
            review: None,
            reviewer_definitions: None,
            follows,
            executable: exe(),
        },
    )
    .unwrap()
    .receipt
}

fn bytes(r: &Receipt) -> Vec<u8> {
    serde_json::to_vec(&r.to_value()).unwrap()
}

/// What a check of `receipt` finds against `list`, with the one key and
/// the one executable listed.
fn run(receipt: &[u8], list: &ListOfChecks, follows: Option<&[u8]>) -> Report {
    check(&Inputs {
        receipt,
        list,
        keys: &[test_device().public()],
        executables: &[exe()],
        commit: COMMIT,
        tree: TREE,
        reviewer_definitions: None,
        follows,
    })
}

fn only_refusal(report: &Report) -> String {
    assert_eq!(report.refusals.len(), 1, "{:?}", report.refusals);
    report.refusals[0].reason()
}

/// Makes every result of `b` an own check bound to the receipt's tree.
fn own_checks(b: &mut Body) {
    for r in &mut b.results {
        r.evidence_class = OWN_CHECK.to_owned();
        r.tree = Some(TREE.to_owned());
    }
}

/// A receipt with `body` re-signed after `edit`, so that only what the
/// edit changes is wrong with it.
fn resigned(edit: impl FnOnce(&mut Body)) -> Vec<u8> {
    let mut body = made(None).body;
    edit(&mut body);
    bytes(&Receipt::sign(&test_device(), body).unwrap())
}

#[test]
fn an_honest_receipt_is_accepted_and_every_check_is_a_gap_in_this_first_cut() {
    let report = run(&bytes(&made(None)), &list(), None);

    assert!(report.accepted());
    assert!(report.answered.is_empty());
    assert_eq!(report.gaps.len(), 3);
    for gap in &report.gaps[..2] {
        assert_eq!(gap.why, GapReason::Claim);
        assert_eq!(
            gap.why.reason(),
            "its evidence class claim is below own check"
        );
    }
}

#[test]
fn a_check_with_a_passing_own_check_is_answered() {
    let receipt = resigned(|b| {
        own_checks(b);
        b.results[1].passed = false;
    });

    let report = run(&receipt, &list(), None);

    assert!(report.accepted());
    assert_eq!(report.answered, ["fmt"]);
    assert_eq!(report.gaps[0].name, "lint");
    assert_eq!(report.gaps[0].why.reason(), "its result failed");
}

#[test]
fn a_check_without_a_result_or_under_another_entry_is_a_gap() {
    let receipt = resigned(|b| {
        b.results.remove(0);
        b.results[0].entry_digest = Digest::of(&[b"other"]);
    });

    let report = run(&receipt, &list(), None);

    assert!(report.accepted());
    let reasons: Vec<&str> = report.gaps[..2].iter().map(|g| g.why.reason()).collect();
    assert_eq!(
        reasons,
        [
            "the receipt holds no result for it",
            "its result is for another entry of the list of checks"
        ]
    );
}

#[test]
fn a_receipt_with_one_changed_byte_is_refused() {
    let good = bytes(&made(None));
    let mut seen = 0;

    for i in 0..good.len() {
        let mut bad = good.clone();
        bad[i] ^= 1;
        assert!(!run(&bad, &list(), None).accepted(), "byte {i}");
        seen += 1;
    }
    assert_eq!(seen, good.len());
}

#[test]
fn a_receipt_that_does_not_parse_is_refused_and_answers_nothing() {
    for bad in [&b"{"[..], &vec![b' '; super::super::receipt::MAX_SIZE + 1]] {
        let report = run(bad, &list(), None);

        assert!(!report.accepted());
        assert!(only_refusal(&report).contains("receipt"));
        assert!(report.answered.is_empty());
        assert_eq!(report.gaps.len(), 3);
        assert_eq!(report.gaps[0].why, GapReason::Refused);
        assert_eq!(report.gaps[2].name, "review");
    }
}

#[test]
fn a_signature_of_another_kind_is_refused() {
    use key::signing::SignatureKind;
    let mut receipt = made(None);
    receipt.signature = test_device()
        .sign(SignatureKind::KeyEvent, &receipt.body.to_value())
        .unwrap();

    let report = run(&bytes(&receipt), &list(), None);

    assert!(only_refusal(&report).contains("domain tag"));
}

#[test]
fn a_key_or_executable_not_listed_is_refused() {
    let r = bytes(&made(None));
    let other = key::signing::DeviceKey::from_seed(&format!("ed25519:{}", "09".repeat(32)))
        .unwrap()
        .public();
    let by_key = check(&Inputs {
        receipt: &r,
        list: &list(),
        keys: &[other],
        executables: &[exe()],
        commit: COMMIT,
        tree: TREE,
        reviewer_definitions: None,
        follows: None,
    });
    let by_exe = check(&Inputs {
        receipt: &r,
        list: &list(),
        keys: &[test_device().public()],
        executables: &[Digest::of(&[b"other"])],
        commit: COMMIT,
        tree: TREE,
        reviewer_definitions: None,
        follows: None,
    });

    assert!(only_refusal(&by_key).contains("signing key is not one"));
    assert!(only_refusal(&by_exe).contains("executable digest is not one"));
}

#[test]
fn another_list_commit_or_tree_is_refused() {
    let other_list = ListOfChecks::parse(b"fmt|cargo fmt --all\nlint|cargo clippy\n").unwrap();
    let r = bytes(&made(None));

    let by_list = run(&r, &other_list, None);
    let by_commit = check(&Inputs {
        receipt: &r,
        list: &list(),
        keys: &[test_device().public()],
        executables: &[exe()],
        commit: "3333333333333333333333333333333333333333",
        tree: TREE,
        reviewer_definitions: None,
        follows: None,
    });
    let by_tree = check(&Inputs {
        receipt: &r,
        list: &list(),
        keys: &[test_device().public()],
        executables: &[exe()],
        commit: COMMIT,
        tree: "4444444444444444444444444444444444444444",
        reviewer_definitions: None,
        follows: None,
    });

    assert!(only_refusal(&by_list).contains("list of checks"));
    assert!(only_refusal(&by_commit).contains("commit"));
    assert!(only_refusal(&by_tree).contains("tree"));
}

#[test]
fn an_earlier_receipt_it_names_must_be_given_and_be_the_one() {
    let earlier = bytes(&made(None));
    let later = bytes(&made(Some(&earlier)));

    assert!(run(&later, &list(), Some(&earlier)).accepted());
    let missing = run(&later, &list(), None);
    let wrong = run(&later, &list(), Some(b"something else"));
    assert!(only_refusal(&missing).contains("not given"));
    assert!(only_refusal(&wrong).contains("not the one it names"));
    assert!(run(&bytes(&made(None)), &list(), Some(&earlier)).accepted());
}

#[test]
fn a_check_with_two_results_is_refused() {
    let receipt = resigned(|b| {
        let again = b.results[0].clone();
        b.results.push(again);
    });

    assert!(only_refusal(&run(&receipt, &list(), None)).contains("two results"));
}

#[test]
fn every_reason_to_refuse_is_named_at_once() {
    let r = bytes(&made(None));
    let report = check(&Inputs {
        receipt: &r,
        list: &list(),
        keys: &[],
        executables: &[],
        commit: "x",
        tree: "y",
        reviewer_definitions: None,
        follows: None,
    });

    assert_eq!(
        report.refusals,
        [
            Refusal::Key,
            Refusal::Executable,
            Refusal::Commit,
            Refusal::Tree
        ]
    );
    assert_eq!(
        report.refusals[0].reason(),
        "the signing key is not one the default branch lists"
    );
}

#[test]
fn the_report_prints_its_decision_refusals_answers_and_gaps() {
    let report = Report {
        refusals: vec![Refusal::Commit],
        answered: vec!["a".into()],
        gaps: vec![Gap {
            name: "b".into(),
            why: GapReason::NoResult,
        }],
    };

    assert_eq!(
        report.to_value(),
        json!({
            "accepted": false,
            "refusals": [{"reason": "the commit is not the head under check"}],
            "answered": ["a"],
            "gaps": [{"name": "b", "reason": "the receipt holds no result for it"}],
        })
    );
}

#[test]
fn an_evidence_class_ranks_by_the_own_check_bar() {
    assert!(rank(OWN_CHECK) < rank(WITNESS_CHECK));
    assert!(rank(WITNESS_CHECK) < rank(CI_ATTESTED));
    assert_eq!(rank("claim"), 0);
    assert_eq!(rank("something else"), 0);
    assert_eq!(rank("own check"), 1);
}

#[test]
fn a_class_above_own_check_answers_no_check() {
    for class in [WITNESS_CHECK, CI_ATTESTED] {
        let receipt = resigned(|b| {
            for r in &mut b.results {
                r.evidence_class = class.to_owned();
            }
        });

        let report = run(&receipt, &list(), None);

        assert!(report.answered.is_empty(), "{class}");
        let expected: Vec<Gap> = ["fmt", "lint"]
            .into_iter()
            .map(|name| Gap {
                name: name.to_owned(),
                why: GapReason::Above,
            })
            .chain([review_gap()])
            .collect();
        assert_eq!(report.gaps, expected, "{class}");
    }
}

#[test]
fn a_class_the_check_does_not_know_is_named_unrecognized_not_echoed() {
    let receipt = resigned(|b| b.results[0].evidence_class = "trust me".to_owned());

    let report = run(&receipt, &list(), None);

    assert_eq!(
        report.gaps[0].why.reason(),
        "its evidence class unrecognized is below own check"
    );
}

#[test]
fn the_review_is_always_a_gap_and_never_answered_even_when_it_says_approve() {
    let receipt = resigned(|b| {
        own_checks(b);
        b.review = Some(crate::result_receipt::receipt::Review {
            digest: Digest::of(&[b"approve"]),
            content: "approve".to_owned(),
        });
    });

    let report = run(&receipt, &list(), None);

    assert!(report.accepted());
    assert_eq!(report.answered, ["fmt", "lint"]);
    assert!(!report.answered.iter().any(|n| n == REVIEW));
    assert_eq!(report.gaps.len(), 1);
    assert_eq!(report.gaps[0].name, "review");
    assert!(report.gaps[0].why.reason().contains("author's own word"));
    assert!(report.gaps[0].why.reason().contains("not run again"));
}

fn with_definitions(receipt: &[u8], named: bool, given: Option<&[u8]>) -> Report {
    let _ = receipt;
    let receipt = resigned(|b| {
        b.reviewer_definitions = named.then(|| Digest::of(&[b"definitions"]));
    });
    check(&Inputs {
        receipt: &receipt,
        list: &list(),
        keys: &[test_device().public()],
        executables: &[exe()],
        commit: COMMIT,
        tree: TREE,
        reviewer_definitions: given,
        follows: None,
    })
}

#[test]
fn the_reviewer_definitions_must_be_the_default_branch_s() {
    assert!(with_definitions(b"", true, Some(b"definitions")).accepted());
    assert!(with_definitions(b"", false, None).accepted());
    for (named, given, want) in [
        (true, Some(&b"other"[..]), "are not the default branch's"),
        (true, None, "none are given"),
        (
            false,
            Some(&b"definitions"[..]),
            "names no reviewer definitions",
        ),
    ] {
        let report = with_definitions(b"", named, given);
        assert!(
            only_refusal(&report).contains(want),
            "{:?}",
            report.refusals
        );
    }
}

/// A receipt of both checks, each an own check bound to `tree`, after
/// `edit`, naming `follows` as its earlier receipt.
fn bound(tree: &str, follows: Option<&[u8]>, edit: impl FnOnce(&mut Body)) -> Vec<u8> {
    let mut body = made(None).body;
    own_checks(&mut body);
    body.tree = tree.to_owned();
    body.follows = follows.map(|f| Digest::of(&[f]));
    edit(&mut body);
    bytes(&Receipt::sign(&test_device(), body).unwrap())
}

#[test]
fn a_different_answer_for_an_input_the_earlier_receipt_answered_is_refused() {
    let earlier = bound(TREE, None, |_| {});

    let same = run(
        &bound(TREE, Some(&earlier), |_| {}),
        &list(),
        Some(&earlier),
    );
    let flipped = run(
        &bound(TREE, Some(&earlier), |b| b.results[0].passed = false),
        &list(),
        Some(&earlier),
    );

    assert!(same.accepted(), "{:?}", same.refusals);
    assert_eq!(flipped.refusals, [Refusal::Contradicts("fmt".into())]);
    assert!(only_refusal(&flipped).contains("another answer for fmt"));
}

#[test]
fn an_earlier_receipt_is_compared_on_every_entry_by_each_result_s_own_tree() {
    let other = TREE.replace('2', "5");
    // The earlier receipt is of another tree, and answered lint on this
    // one: a result it reused, or one bound before the commit moved.
    let earlier = bound(&other, None, |b| {
        b.results[0].tree = Some(other.clone());
        b.results[0].passed = false;
    });

    let report = run(
        &bound(TREE, Some(&earlier), |b| b.results[1].passed = false),
        &list(),
        Some(&earlier),
    );

    assert_eq!(report.refusals, [Refusal::Contradicts("lint".into())]);
}

#[test]
fn an_unbound_result_is_never_compared_with_the_earlier_receipt() {
    let earlier = bytes(&made(None));
    let later = resigned(|b| {
        b.follows = Some(Digest::of(&[earlier.as_slice()]));
        b.results[0].passed = false;
    });

    assert!(run(&later, &list(), Some(&earlier)).accepted());
}

#[test]
fn an_own_check_on_another_tree_or_on_none_is_refused() {
    let elsewhere = bound(TREE, None, |b| {
        b.results[0].tree = Some(TREE.replace('2', "6"))
    });
    let unbound = bound(TREE, None, |b| b.results[1].tree = None);

    let elsewhere = run(&elsewhere, &list(), None);
    let unbound = run(&unbound, &list(), None);

    assert_eq!(elsewhere.refusals, [Refusal::OffTree("fmt".into())]);
    assert!(only_refusal(&elsewhere).contains("its result for fmt is an own check on a tree"));
    assert_eq!(unbound.refusals, [Refusal::OffTree("lint".into())]);
    assert!(unbound.answered.is_empty());
}

#[test]
fn a_bound_own_check_answers_its_check() {
    let report = run(&bound(TREE, None, |_| {}), &list(), None);

    assert!(report.accepted());
    assert_eq!(report.answered, ["fmt", "lint"]);
}

#[test]
fn each_refusal_says_why_and_keeps_a_fixed_detail() {
    for (refusal, reason) in [
        (
            Refusal::Unread("malformed receipt: x".into()),
            "malformed receipt: x",
        ),
        (
            Refusal::EarlierUnread("y".into()),
            "the earlier receipt does not read: y",
        ),
        (
            Refusal::Signature,
            "the signature does not verify under the result receipt's domain tag",
        ),
        (Refusal::TwoResults, "a check has two results"),
    ] {
        assert_eq!(refusal.reason(), reason);
    }
    assert_eq!(
        Refusal::Unread("whatever".into()).detail(),
        "the receipt does not read under the strict schema"
    );
    assert_eq!(
        Refusal::EarlierUnread("z".into()).detail(),
        "the earlier receipt does not read"
    );
    assert_eq!(
        Refusal::Contradicts("fmt".into()).occurrence(),
        Occurrence::Keyed {
            kind: Kind::Rejected,
            counter: Counter::ResultReceiptRefused,
            operation: "result-receipt check",
            detail: "another answer than the earlier receipt's on the same tree, for check",
            key: "fmt",
        }
    );
}

#[test]
fn a_refusal_that_names_a_check_says_so_in_its_exact_words() {
    assert_eq!(
        Refusal::Contradicts("fmt".into()).reason(),
        "it gives another answer for fmt, which the earlier receipt answered on the same tree"
    );
    assert_eq!(
        Refusal::OffTree("lint".into()).reason(),
        "its result for lint is an own check on a tree that is not the receipt's, which raises its class"
    );
    assert_eq!(
        Refusal::OffTree("lint".into()).detail(),
        "an own check result not on the receipt's tree, for check"
    );
    assert_eq!(Refusal::OffTree("lint".into()).check(), Some("lint"));
}

#[test]
fn an_earlier_receipt_that_does_not_read_is_refused() {
    let earlier = b"not a receipt".to_vec();
    let later = resigned(|b| b.follows = Some(Digest::of(&[earlier.as_slice()])));

    let report = run(&later, &list(), Some(&earlier));

    assert!(only_refusal(&report).contains("earlier receipt does not read"));
}

#[test]
fn a_refusal_is_audited_under_its_counter_keyed_by_the_check_it_names() {
    let named = Refusal::OffTree("fmt".into());
    let plain = Refusal::Signature;

    assert_eq!(named.check(), Some("fmt"));
    assert_eq!(plain.check(), None);
    assert_eq!(
        named.occurrence(),
        Occurrence::Keyed {
            kind: Kind::Rejected,
            counter: Counter::ResultReceiptRefused,
            operation: "result-receipt check",
            detail: "an own check result not on the receipt's tree, for check",
            key: "fmt",
        }
    );
    assert_eq!(
        plain.occurrence(),
        Occurrence::Degraded {
            kind: Kind::Rejected,
            counter: Counter::ResultReceiptRefused,
            operation: "result-receipt check",
            detail: "the signature does not verify under the result receipt's domain tag",
        }
    );
}

#[test]
fn a_gap_is_audited_under_its_counter_keyed_by_its_check() {
    let gap = Gap {
        name: "lint".into(),
        why: GapReason::Failed,
    };

    assert_eq!(
        gap.occurrence(),
        Occurrence::Keyed {
            kind: Kind::Rejected,
            counter: Counter::ResultReceiptGap,
            operation: "result-receipt check",
            detail: "a gap, a failed result, for check",
            key: "lint",
        }
    );
}

#[test]
fn each_gap_has_a_fixed_detail_of_its_own() {
    let all = [
        GapReason::Refused,
        GapReason::NoResult,
        GapReason::OtherEntry,
        GapReason::Failed,
        GapReason::Claim,
        GapReason::Unrecognized,
        GapReason::Above,
        GapReason::Review,
    ];
    let details: std::collections::BTreeSet<&str> = all.iter().map(|w| w.detail()).collect();
    let reasons: std::collections::BTreeSet<&str> = all.iter().map(|w| w.reason()).collect();

    assert_eq!((details.len(), reasons.len()), (all.len(), all.len()));
    assert!(details.iter().all(|d| d.starts_with("a gap, ")));
}
