use super::*;
use std::collections::BTreeMap;

use crate::result_receipt::make::{self, Captured, Inputs as Made};
use crate::result_receipt::receipt::{Body, test_device};

const LIST: &[u8] = b"fmt|cargo fmt\nlint|cargo clippy\n";
const COMMIT: &str = "1111111111111111111111111111111111111111";
const TREE: &str = "2222222222222222222222222222222222222222";

fn exe() -> Digest {
    Digest::of(&[b"parinn"])
}

fn list() -> CheckList {
    CheckList::parse(LIST).unwrap()
}

/// A receipt of both checks, passing and unbound, as `make` signs it.
fn made(follows: Option<&[u8]>) -> Receipt {
    let list = list();
    let captured: BTreeMap<String, Captured> = [("fmt", 4), ("lint", 6)]
        .into_iter()
        .map(|(name, seq)| {
            let c = crate::result_receipt::make::tests::captured(seq, true, None);
            (name.to_owned(), c)
        })
        .collect();
    make::make(
        &test_device(),
        &Made {
            list: &list,
            commit: COMMIT,
            tree: TREE,
            captured: &captured,
            review: None,
            reviewer_definitions: None,
            follows,
            executable: exe(),
        },
    )
    .unwrap()
}

fn bytes(r: &Receipt) -> Vec<u8> {
    serde_json::to_vec(&r.to_value()).unwrap()
}

/// What a check of `receipt` finds against `list`, with the one key and
/// the one executable listed.
fn run(receipt: &[u8], list: &CheckList, follows: Option<&[u8]>) -> Report {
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

fn only_refusal(report: &Report) -> &str {
    assert_eq!(report.refusals.len(), 1, "{:?}", report.refusals);
    &report.refusals[0]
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
        assert_eq!(gap.reason, "its evidence class claim is below own check");
    }
}

#[test]
fn a_check_with_a_passing_own_check_is_answered() {
    let receipt = resigned(|b| {
        for r in &mut b.results {
            r.evidence_class = "own check".to_owned();
        }
        b.results[1].passed = false;
    });

    let report = run(&receipt, &list(), None);

    assert!(report.accepted());
    assert_eq!(report.answered, ["fmt"]);
    assert_eq!(report.gaps[0].name, "lint");
    assert_eq!(report.gaps[0].reason, "its result failed");
}

#[test]
fn a_check_without_a_result_or_under_another_entry_is_a_gap() {
    let receipt = resigned(|b| {
        b.results.remove(0);
        b.results[0].entry_digest = Digest::of(&[b"other"]);
    });

    let report = run(&receipt, &list(), None);

    assert!(report.accepted());
    let reasons: Vec<&str> = report.gaps[..2].iter().map(|g| g.reason.as_str()).collect();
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
        assert_eq!(report.gaps[0].reason, "the receipt is refused");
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
    let other = key::signing::DeviceKey::from_seed(&"09".repeat(32))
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
    let other_list = CheckList::parse(b"fmt|cargo fmt --all\nlint|cargo clippy\n").unwrap();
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
            "the signing key is not one the default branch lists",
            "the executable digest is not one the default branch locks",
            "the commit is not the head under check",
            "the tree is not the head's tree",
        ]
    );
}

#[test]
fn the_report_prints_its_decision_refusals_answers_and_gaps() {
    let report = Report {
        refusals: vec!["why".into()],
        answered: vec!["a".into()],
        gaps: vec![Gap {
            name: "b".into(),
            reason: "because".into(),
        }],
    };

    assert_eq!(
        report.to_value(),
        json!({
            "accepted": false,
            "refusals": [{"reason": "why"}],
            "answered": ["a"],
            "gaps": [{"name": "b", "reason": "because"}],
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
        let above =
            "its evidence class is above own check, which no result receipt may claim (ENG-42)";
        let expected: Vec<Gap> = ["fmt", "lint"]
            .into_iter()
            .map(|name| Gap {
                name: name.to_owned(),
                reason: above.to_owned(),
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
        report.gaps[0].reason,
        "its evidence class unrecognized is below own check"
    );
}

#[test]
fn the_review_is_always_a_gap_and_never_answered_even_when_it_says_approve() {
    let receipt = resigned(|b| {
        for r in &mut b.results {
            r.evidence_class = "own check".to_owned();
        }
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
    assert!(report.gaps[0].reason.contains("author's own word"));
    assert!(report.gaps[0].reason.contains("not run again"));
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

#[test]
fn a_different_answer_for_an_input_the_earlier_receipt_answered_is_refused() {
    let earlier = bytes(&made(None));
    let later = |edit: fn(&mut Body)| {
        let mut body = made(Some(&earlier)).body;
        edit(&mut body);
        bytes(&Receipt::sign(&test_device(), body).unwrap())
    };

    let flipped = run(
        &later(|b| b.results[0].passed = false),
        &list(),
        Some(&earlier),
    );
    let other_tree = run(
        &later(|b| {
            b.results[0].passed = false;
            b.tree = TREE.replace('2', "5");
        }),
        &list(),
        Some(&earlier),
    );

    assert!(only_refusal(&flipped).contains("another answer for fmt"));
    // Another tree is another input; only the tree check refuses it.
    assert!(only_refusal(&other_tree).contains("tree"));
}

#[test]
fn an_earlier_receipt_that_does_not_read_is_refused() {
    let earlier = b"not a receipt".to_vec();
    let later = resigned(|b| b.follows = Some(Digest::of(&[earlier.as_slice()])));

    let report = run(&later, &list(), Some(&earlier));

    assert!(only_refusal(&report).contains("earlier receipt does not read"));
}
