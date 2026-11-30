use super::*;
use crate::result_receipt::check_events::{CallInterval, LinePlace};
use crate::result_receipt::receipt::test_device as device;
use crate::result_receipt::receipt::test_event as at;

const LIST: &[u8] = b"fmt|cargo fmt\nlint|cargo clippy\ntest|cargo test\n";
const TREE: &str = "2222222222222222222222222222222222222222";

/// A check's events answered by event `seq`, passing or not, on `tree`.
pub(crate) fn on_tree(seq: u64, passed: bool, tree: Option<&str>) -> CheckOnTree {
    CheckOnTree {
        events: CheckEvents {
            call: at(seq - 1),
            passed,
            ran: CallInterval {
                tool_use_id: format!("t{seq}"),
                called: LinePlace {
                    seq: at(seq - 1).seq,
                    transcript_timestamp: None,
                },
                answered: Some(LinePlace {
                    seq: at(seq).seq,
                    transcript_timestamp: None,
                }),
                background: false,
            },
        },
        tree: tree.map(str::to_owned),
    }
}

fn inputs<'a>(list: &'a ListOfChecks, found: &'a BTreeMap<String, CheckOnTree>) -> Inputs<'a> {
    Inputs {
        list,
        commit: "c",
        tree: TREE,
        found,
        review: None,
        reviewer_definitions: None,
        follows: None,
        executable: Digest::of(&[b"exe"]),
    }
}

/// The body `make` signs over `i` for this node's key.
fn body_of(i: &Inputs) -> Result<Body, MakeError> {
    let earlier = earlier(i.follows, &device().public()).ok().flatten();
    body(i, earlier.as_ref())
}

/// The bytes of the receipt `key` signs over `found`.
fn signed(key: &DeviceKey, list: &ListOfChecks, found: &BTreeMap<String, CheckOnTree>) -> Vec<u8> {
    let signed = make(key, &inputs(list, found)).unwrap();
    serde_json::to_vec(&signed.receipt.to_value()).unwrap()
}

fn by_name(items: Vec<(&str, CheckOnTree)>) -> BTreeMap<String, CheckOnTree> {
    items.into_iter().map(|(n, c)| (n.to_owned(), c)).collect()
}

#[test]
fn each_unbound_result_is_a_claim_bound_to_its_entry_in_the_list_s_order() {
    let list = ListOfChecks::parse(LIST).unwrap();
    let found = by_name(vec![
        ("test", on_tree(8, false, None)),
        ("fmt", on_tree(4, true, None)),
    ]);

    let body = body_of(&inputs(&list, &found)).unwrap();

    assert_eq!(body.list_digest, list.digest);
    let names: Vec<&str> = body.results.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["fmt", "test"]);
    let fmt = &body.results[0];
    assert_eq!(fmt.entry_digest, list.checks[0].entry_digest);
    assert_eq!((fmt.passed, fmt.tree.as_deref()), (true, None));
    assert_eq!(fmt.reuse, Reuse::Fresh);
    assert!(!body.results[1].passed);
    assert!(body.results.iter().all(|r| r.evidence_class == CLAIM));
    assert_eq!((body.review, body.follows), (None, None));
}

#[test]
fn a_result_bound_to_the_receipt_s_tree_is_an_own_check_and_one_on_another_is_no_result() {
    let list = ListOfChecks::parse(LIST).unwrap();
    let other = TREE.replace('2', "3");
    let found = by_name(vec![
        ("fmt", on_tree(4, true, Some(TREE))),
        ("lint", on_tree(6, true, Some(&other))),
    ]);

    let body = body_of(&inputs(&list, &found)).unwrap();

    assert_eq!(body.results.len(), 1);
    assert_eq!(body.results[0].name, "fmt");
    assert_eq!(body.results[0].evidence_class, OWN_CHECK);
    assert_eq!(body.results[0].tree.as_deref(), Some(TREE));
}

#[test]
fn the_review_outcome_and_the_earlier_receipt_are_signed_as_given() {
    let list = ListOfChecks::parse(LIST).unwrap();
    let none = BTreeMap::new();
    let earlier = signed(&device(), &list, &none);
    let mut i = inputs(&list, &none);
    i.review = Some(b"all clear\n");
    i.follows = Some(&earlier);

    let body = body_of(&i).unwrap();

    let review = body.review.unwrap();
    assert_eq!(review.content, "all clear\n");
    assert_eq!(review.digest, Digest::of(&[b"all clear\n"]));
    assert_eq!(body.follows, Some(Digest::of(&[earlier.as_slice()])));
    assert!(body.results.is_empty());
}

#[test]
fn the_reviewer_definitions_are_bound_by_digest_and_null_when_not_given() {
    let list = ListOfChecks::parse(LIST).unwrap();
    let none = BTreeMap::new();
    let mut i = inputs(&list, &none);
    assert_eq!(body_of(&i).unwrap().reviewer_definitions, None);

    i.reviewer_definitions = Some(b"definitions");

    assert_eq!(
        body_of(&i).unwrap().reviewer_definitions,
        Some(Digest::of(&[b"definitions"]))
    );
}

#[test]
fn a_review_outcome_that_is_not_text_is_an_error() {
    let list = ListOfChecks::parse(LIST).unwrap();
    let none = BTreeMap::new();
    let mut i = inputs(&list, &none);
    i.review = Some(b"\xff\xfe");

    assert!(matches!(body_of(&i), Err(MakeError::ReviewNotText)));
}

#[test]
fn make_signs_and_a_check_of_the_signature_passes() {
    let list = ListOfChecks::parse(LIST).unwrap();
    let found = by_name(vec![("fmt", on_tree(4, true, None))]);

    let signed = make(&device(), &inputs(&list, &found)).unwrap();

    assert!(signed.receipt.verify().is_ok());
    assert_eq!(signed.receipt.public, device().public());
    assert_eq!(signed.not_reused, None);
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

/// An earlier receipt by `key`: fmt passing on this tree, lint on
/// another, test unbound.
fn earlier_by(key: &DeviceKey, list: &ListOfChecks) -> Vec<u8> {
    let other = TREE.replace('2', "3");
    let mut i_found = by_name(vec![
        ("fmt", on_tree(4, true, Some(TREE))),
        ("test", on_tree(8, true, None)),
    ]);
    let fmt_and_test = signed(key, list, &i_found);
    // lint's result is on another tree, which make leaves out of a
    // receipt for this one, so its earlier receipt is one for that tree.
    i_found = by_name(vec![("lint", on_tree(6, true, Some(&other)))]);
    let mut i = inputs(list, &i_found);
    i.tree = &other;
    let mut receipt = Receipt::parse(&fmt_and_test).unwrap();
    receipt.body.results.extend(body(&i, None).unwrap().results);
    let receipt = Receipt::sign(key, receipt.body).unwrap();
    serde_json::to_vec(&receipt.to_value()).unwrap()
}

#[test]
fn a_check_with_no_fresh_result_reuses_the_earlier_result_for_its_entry_on_this_tree() {
    let list = ListOfChecks::parse(LIST).unwrap();
    let earlier = earlier_by(&device(), &list);
    let none = BTreeMap::new();
    let mut i = inputs(&list, &none);
    i.follows = Some(&earlier);

    let body = body_of(&i).unwrap();

    assert_eq!(
        body.results.len(),
        1,
        "lint's tree and test's unbound one are not this tree"
    );
    let fmt = &body.results[0];
    assert_eq!(fmt.name, "fmt");
    assert_eq!(fmt.reuse, Reuse::Reused);
    assert_eq!(fmt.evidence_class, OWN_CHECK);
    assert_eq!(fmt.tree.as_deref(), Some(TREE));
}

#[test]
fn a_fresh_result_is_signed_before_any_earlier_result() {
    let list = ListOfChecks::parse(LIST).unwrap();
    let earlier = earlier_by(&device(), &list);
    let found = by_name(vec![("fmt", on_tree(20, false, None))]);
    let mut i = inputs(&list, &found);
    i.follows = Some(&earlier);

    let body = body_of(&i).unwrap();

    assert_eq!(body.results[0].reuse, Reuse::Fresh);
    assert!(!body.results[0].passed, "the fresh result failed");
}

/// What `make` signs over no fresh result with `follows` as the earlier
/// receipt.
fn following(follows: &[u8]) -> Signed {
    let list = ListOfChecks::parse(LIST).unwrap();
    let none = BTreeMap::new();
    let mut i = inputs(&list, &none);
    i.follows = Some(follows);
    make(&device(), &i).unwrap()
}

#[test]
fn an_earlier_receipt_another_key_signed_or_that_does_not_read_is_named_and_reused_from_never() {
    let list = ListOfChecks::parse(LIST).unwrap();
    let other = DeviceKey::from_seed(&"09".repeat(32)).unwrap();
    let foreign = earlier_by(&other, &list);

    for (follows, why) in [
        (&foreign[..], NotReused::OtherSigner),
        (b"not a receipt", NotReused::Unreadable),
    ] {
        let signed = following(follows);

        assert_eq!(signed.not_reused, Some(why));
        assert!(signed.receipt.body.results.is_empty());
        assert_eq!(
            signed.receipt.body.follows,
            Some(Digest::of(&[follows])),
            "the earlier receipt is named as given"
        );
    }
}

#[test]
fn an_own_earlier_receipt_with_a_changed_byte_is_reused_from_never() {
    let list = ListOfChecks::parse(LIST).unwrap();
    let mut earlier = Receipt::parse(&earlier_by(&device(), &list)).unwrap();
    earlier.body.results[0].passed = false;
    let tampered = serde_json::to_vec(&earlier.to_value()).unwrap();

    let signed = following(&tampered);

    assert_eq!(signed.not_reused, Some(NotReused::Unverified));
    assert!(signed.receipt.body.results.is_empty());
}

#[test]
fn each_reason_to_reuse_nothing_is_audited_under_its_counter_with_a_fixed_detail() {
    use audit::entry::{Counter, Kind, Occurrence};

    let all = [
        NotReused::Unreadable,
        NotReused::OtherSigner,
        NotReused::Unverified,
    ];
    let details: std::collections::BTreeSet<&str> = all.iter().map(|n| n.detail()).collect();
    assert_eq!(details.len(), all.len());
    for why in all {
        assert_eq!(
            why.occurrence(),
            Occurrence::Degraded {
                kind: Kind::Dropped,
                counter: Counter::ResultReceiptNotReused,
                operation: "result-receipt make",
                detail: why.detail(),
            }
        );
    }
    assert!(
        NotReused::Unreadable.detail().contains("does not read"),
        "{}",
        NotReused::Unreadable.detail()
    );
}

/// `c`, its call and result in the writer `name` names.
fn in_writer(mut c: CheckOnTree, name: &[u8]) -> CheckOnTree {
    let writer = record::id::WriterId::parse(&Digest::of(&[name]).to_hex()).unwrap();
    c.events.call.writer = writer;
    c
}

#[test]
fn a_result_bound_to_the_tree_stands_before_an_unbound_one_and_another_tree_s_never() {
    let other = TREE.replace('2', "3");
    let bound = on_tree(4, true, Some(TREE));

    assert_eq!(
        choose([on_tree(8, false, None), bound.clone()], TREE),
        Some(bound)
    );
    assert_eq!(choose([on_tree(4, false, Some(&other))], TREE), None);
    assert_eq!(choose([], TREE), None);
}

#[test]
fn among_equals_a_failure_stands_before_a_pass_then_the_greatest_call() {
    let failed = on_tree(4, false, None);
    assert_eq!(
        choose([failed.clone(), on_tree(8, true, None)], TREE),
        Some(failed)
    );
    assert_eq!(
        choose([on_tree(8, true, None), on_tree(4, true, None)], TREE),
        Some(on_tree(8, true, None))
    );
}

#[test]
fn between_unbound_passes_of_two_writers_the_greater_writer_stands_whatever_its_seq() {
    let (a, b) = (
        in_writer(on_tree(9, true, None), b"a"),
        in_writer(on_tree(4, true, None), b"b"),
    );
    let (greater, lesser) = if a.events.call.writer > b.events.call.writer {
        (
            in_writer(on_tree(4, true, None), b"a"),
            in_writer(on_tree(9, true, None), b"b"),
        )
    } else {
        (b, a)
    };
    assert!(greater.events.call.seq < lesser.events.call.seq);

    for order in [[greater.clone(), lesser.clone()], [lesser, greater.clone()]] {
        assert_eq!(choose(order, TREE), Some(greater.clone()));
    }
}

#[test]
fn the_choice_never_depends_on_the_order_candidates_were_read_in() {
    let (a, b) = (
        in_writer(on_tree(9, true, None), b"a"),
        in_writer(on_tree(4, true, None), b"b"),
    );
    let first = a.events.call.max(b.events.call);

    for order in [[a.clone(), b.clone()], [b, a]] {
        assert_eq!(choose(order, TREE).map(|c| c.events.call), Some(first));
    }
}
