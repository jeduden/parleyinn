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

/// The bytes of the receipt `key` signs over `captured`.
fn signed(key: &DeviceKey, list: &CheckList, captured: &BTreeMap<String, Captured>) -> Vec<u8> {
    let receipt = make(key, &inputs(list, captured)).unwrap();
    serde_json::to_vec(&receipt.to_value()).unwrap()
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

    let body = body(&inputs(&list, &captured), &device().public()).unwrap();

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

    let body = body(&inputs(&list, &captured), &device().public()).unwrap();

    assert_eq!(body.results.len(), 1);
    assert_eq!(body.results[0].name, "fmt");
    assert_eq!(body.results[0].evidence_class, OWN_CHECK);
    assert_eq!(body.results[0].tree.as_deref(), Some(TREE));
}

#[test]
fn the_review_outcome_and_the_earlier_receipt_are_signed_as_given() {
    let list = CheckList::parse(LIST).unwrap();
    let none = BTreeMap::new();
    let earlier = signed(&device(), &list, &none);
    let mut i = inputs(&list, &none);
    i.review = Some(b"all clear\n");
    i.follows = Some(&earlier);

    let body = body(&i, &device().public()).unwrap();

    let review = body.review.unwrap();
    assert_eq!(review.content, "all clear\n");
    assert_eq!(review.digest, Digest::of(&[b"all clear\n"]));
    assert_eq!(body.follows, Some(Digest::of(&[earlier.as_slice()])));
    assert!(body.results.is_empty());
}

#[test]
fn the_reviewer_definitions_are_bound_by_digest_and_null_when_not_given() {
    let list = CheckList::parse(LIST).unwrap();
    let none = BTreeMap::new();
    let mut i = inputs(&list, &none);
    assert_eq!(
        body(&i, &device().public()).unwrap().reviewer_definitions,
        None
    );

    i.reviewer_definitions = Some(b"definitions");

    assert_eq!(
        body(&i, &device().public()).unwrap().reviewer_definitions,
        Some(Digest::of(&[b"definitions"]))
    );
}

#[test]
fn a_review_outcome_that_is_not_text_is_an_error() {
    let list = CheckList::parse(LIST).unwrap();
    let none = BTreeMap::new();
    let mut i = inputs(&list, &none);
    i.review = Some(b"\xff\xfe");

    assert!(matches!(
        body(&i, &device().public()),
        Err(MakeError::ReviewNotText)
    ));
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

    let e = MakeError::Earlier(Receipt::parse(b"{").unwrap_err());
    assert!(
        e.to_string().starts_with("read the earlier receipt: "),
        "{e}"
    );
    assert!(e.source().is_some());
    let e = MakeError::ReviewNotText;
    assert!(e.to_string().contains("not text"), "{e}");
    assert!(e.source().is_none());
    let e = MakeError::Sign(KeyError::Malformed("x".into()));
    assert!(e.to_string().starts_with("sign the receipt"));
    assert!(e.source().is_some());
}

/// An earlier receipt by `key`: fmt passing on this tree, lint on
/// another, test unbound.
fn earlier_by(key: &DeviceKey, list: &CheckList) -> Vec<u8> {
    let other = TREE.replace('2', "3");
    let mut i_captured = by_name(vec![
        ("fmt", captured(4, true, Some(TREE))),
        ("test", captured(8, true, None)),
    ]);
    let fmt_and_test = signed(key, list, &i_captured);
    // lint's capture is on another tree, which make leaves out of a
    // receipt for this one, so its earlier receipt is one for that tree.
    i_captured = by_name(vec![("lint", captured(6, true, Some(&other)))]);
    let mut i = inputs(list, &i_captured);
    i.tree = &other;
    let mut receipt = Receipt::parse(&fmt_and_test).unwrap();
    receipt
        .body
        .results
        .extend(body(&i, &key.public()).unwrap().results);
    let receipt = Receipt::sign(key, receipt.body).unwrap();
    serde_json::to_vec(&receipt.to_value()).unwrap()
}

#[test]
fn a_check_with_no_fresh_capture_reuses_the_earlier_result_for_its_entry_on_this_tree() {
    let list = CheckList::parse(LIST).unwrap();
    let earlier = earlier_by(&device(), &list);
    let none = BTreeMap::new();
    let mut i = inputs(&list, &none);
    i.follows = Some(&earlier);

    let body = body(&i, &device().public()).unwrap();

    assert_eq!(
        body.results.len(),
        1,
        "lint's tree and test's unbound one are not this tree"
    );
    let fmt = &body.results[0];
    assert_eq!(fmt.name, "fmt");
    assert_eq!(fmt.origin, Origin::Reused);
    assert_eq!(fmt.evidence_class, OWN_CHECK);
    assert_eq!((fmt.capture, fmt.tree.as_deref()), (at(4), Some(TREE)));
}

#[test]
fn a_fresh_capture_is_signed_before_any_earlier_result() {
    let list = CheckList::parse(LIST).unwrap();
    let earlier = earlier_by(&device(), &list);
    let captured = by_name(vec![("fmt", captured(20, false, None))]);
    let mut i = inputs(&list, &captured);
    i.follows = Some(&earlier);

    let body = body(&i, &device().public()).unwrap();

    assert_eq!(body.results[0].origin, Origin::Fresh);
    assert_eq!(body.results[0].capture, at(20));
}

#[test]
fn nothing_is_reused_from_a_receipt_another_key_signed_and_an_unreadable_one_fails() {
    let list = CheckList::parse(LIST).unwrap();
    let other = DeviceKey::from_seed(&"09".repeat(32)).unwrap();
    let foreign = earlier_by(&other, &list);
    let none = BTreeMap::new();
    let mut i = inputs(&list, &none);
    i.follows = Some(&foreign);

    assert!(body(&i, &device().public()).unwrap().results.is_empty());

    i.follows = Some(b"not a receipt");
    assert!(matches!(
        body(&i, &device().public()),
        Err(MakeError::Earlier(_))
    ));
}
