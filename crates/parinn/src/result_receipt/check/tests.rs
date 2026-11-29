use super::*;
use crate::result_receipt::make::{self, Inputs as Made};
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

/// A receipt of both checks, passing, as `make` signs it.
fn made(follows: Option<&[u8]>) -> Receipt {
    let list = list();
    let results = vec![("fmt".to_owned(), 0), ("lint".to_owned(), 0)];
    make::make(
        &test_device(),
        &Made {
            list: &list,
            commit: COMMIT,
            tree: TREE,
            results: &results,
            review: None,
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
    assert_eq!(report.gaps.len(), 2);
    for gap in &report.gaps {
        assert_eq!(gap.reason, "its evidence class claim is below own check");
    }
}

#[test]
fn a_check_with_a_passing_own_check_is_answered() {
    let receipt = resigned(|b| {
        for r in &mut b.results {
            r.evidence_class = "own check".to_owned();
        }
        b.results[1].exit_status = 3;
    });

    let report = run(&receipt, &list(), None);

    assert!(report.accepted());
    assert_eq!(report.answered, ["fmt"]);
    assert_eq!(report.gaps[0].name, "lint");
    assert_eq!(report.gaps[0].reason, "its exit status is 3");
}

#[test]
fn a_check_without_a_result_or_under_another_entry_is_a_gap() {
    let receipt = resigned(|b| {
        b.results.remove(0);
        b.results[0].entry_digest = Digest::of(&[b"other"]);
    });

    let report = run(&receipt, &list(), None);

    assert!(report.accepted());
    let reasons: Vec<&str> = report.gaps.iter().map(|g| g.reason.as_str()).collect();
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
        assert_eq!(report.gaps.len(), 2);
        assert_eq!(report.gaps[0].reason, "the receipt is refused");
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
        follows: None,
    });
    let by_exe = check(&Inputs {
        receipt: &r,
        list: &list(),
        keys: &[test_device().public()],
        executables: &[Digest::of(&[b"other"])],
        commit: COMMIT,
        tree: TREE,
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
        follows: None,
    });
    let by_tree = check(&Inputs {
        receipt: &r,
        list: &list(),
        keys: &[test_device().public()],
        executables: &[exe()],
        commit: COMMIT,
        tree: "4444444444444444444444444444444444444444",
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
        follows: None,
    });

    assert_eq!(report.refusals.len(), 4);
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
    assert_eq!(rank("claim"), 0);
    assert_eq!(rank("something else"), 0);
    assert_eq!(rank("own check"), 1);
}
