use super::*;
use crate::result_receipt::receipt::test_capture as at;
use crate::result_receipt::receipt::test_device as device;

const LIST: &[u8] = b"fmt|cargo fmt\nlint|cargo clippy\ntest|cargo test\n";
const TREE: &str = "2222222222222222222222222222222222222222";

/// A capture answered by event `seq`, passing or not, on `tree`.
pub(crate) fn captured(seq: u64, passed: bool, tree: Option<&str>) -> Captured {
    Captured {
        capture: Capture {
            call: at(seq - 1),
            result: at(seq),
            passed,
        },
        tree: tree.map(str::to_owned),
    }
}

fn inputs<'a>(list: &'a CheckList, captured: &'a BTreeMap<String, Captured>) -> Inputs<'a> {
    Inputs {
        list,
        commit: "c",
        tree: TREE,
        captured,
        review: None,
        reviewer_definitions: None,
        follows: None,
        executable: Digest::of(&[b"exe"]),
    }
}

fn by_name(items: Vec<(&str, Captured)>) -> BTreeMap<String, Captured> {
    items.into_iter().map(|(n, c)| (n.to_owned(), c)).collect()
}

#[test]
fn each_unbound_capture_is_a_claim_bound_to_its_entry_in_the_list_s_order() {
    let list = CheckList::parse(LIST).unwrap();
    let captured = by_name(vec![
        ("test", captured(8, false, None)),
        ("fmt", captured(4, true, None)),
    ]);

    let body = body(&inputs(&list, &captured)).unwrap();

    assert_eq!(body.list_digest, list.digest);
    let names: Vec<&str> = body.results.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["fmt", "test"]);
    let fmt = &body.results[0];
    assert_eq!(fmt.entry_digest, list.checks[0].entry_digest);
    assert_eq!(
        (fmt.passed, fmt.capture, fmt.tree.as_deref()),
        (true, at(4), None)
    );
    assert_eq!(fmt.origin, Origin::Fresh);
    assert!(!body.results[1].passed);
    assert!(body.results.iter().all(|r| r.evidence_class == CLAIM));
    assert_eq!((body.review, body.follows), (None, None));
}

#[test]
fn a_capture_bound_to_the_receipt_s_tree_is_an_own_check_and_one_on_another_is_no_result() {
    let list = CheckList::parse(LIST).unwrap();
    let other = TREE.replace('2', "3");
    let captured = by_name(vec![
        ("fmt", captured(4, true, Some(TREE))),
        ("lint", captured(6, true, Some(&other))),
    ]);

    let body = body(&inputs(&list, &captured)).unwrap();

    assert_eq!(body.results.len(), 1);
    assert_eq!(body.results[0].name, "fmt");
    assert_eq!(body.results[0].evidence_class, OWN_CHECK);
    assert_eq!(body.results[0].tree.as_deref(), Some(TREE));
}

#[test]
fn the_review_outcome_and_the_earlier_receipt_are_signed_as_given() {
    let list = CheckList::parse(LIST).unwrap();
    let none = BTreeMap::new();
    let mut i = inputs(&list, &none);
    i.review = Some(b"all clear\n");
    i.follows = Some(b"earlier");

    let body = body(&i).unwrap();

    let review = body.review.unwrap();
    assert_eq!(review.content, "all clear\n");
    assert_eq!(review.digest, Digest::of(&[b"all clear\n"]));
    assert_eq!(body.follows, Some(Digest::of(&[b"earlier"])));
    assert!(body.results.is_empty());
}

#[test]
fn the_reviewer_definitions_are_bound_by_digest_and_null_when_not_given() {
    let list = CheckList::parse(LIST).unwrap();
    let none = BTreeMap::new();
    let mut i = inputs(&list, &none);
    assert_eq!(body(&i).unwrap().reviewer_definitions, None);

    i.reviewer_definitions = Some(b"definitions");

    assert_eq!(
        body(&i).unwrap().reviewer_definitions,
        Some(Digest::of(&[b"definitions"]))
    );
}

#[test]
fn a_review_outcome_that_is_not_text_is_an_error() {
    let list = CheckList::parse(LIST).unwrap();
    let none = BTreeMap::new();
    let mut i = inputs(&list, &none);
    i.review = Some(b"\xff\xfe");

    assert!(matches!(body(&i), Err(MakeError::ReviewNotText)));
}

#[test]
fn make_signs_and_a_check_of_the_signature_passes() {
    let list = CheckList::parse(LIST).unwrap();
    let captured = by_name(vec![("fmt", captured(4, true, None))]);

    let receipt = make(&device(), &inputs(&list, &captured)).unwrap();

    assert!(receipt.verify().is_ok());
    assert_eq!(receipt.public, device().public());
}

#[test]
fn each_error_has_its_message_and_signing_keeps_its_cause() {
    use std::error::Error as _;

    let e = MakeError::ReviewNotText;
    assert!(e.to_string().contains("not text"), "{e}");
    assert!(e.source().is_none());
    let e = MakeError::Sign(KeyError::Malformed("x".into()));
    assert!(e.to_string().starts_with("sign the receipt"));
    assert!(e.source().is_some());
}
