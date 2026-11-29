use super::*;
use crate::result_receipt::receipt::test_device as device;

const LIST: &[u8] = b"fmt|cargo fmt\nlint|cargo clippy\ntest|cargo test\n";

fn inputs<'a>(list: &'a CheckList, results: &'a [(String, i32)]) -> Inputs<'a> {
    Inputs {
        list,
        commit: "c",
        tree: "t",
        results,
        review: None,
        reviewer_definitions: None,
        follows: None,
        executable: Digest::of(&[b"exe"]),
    }
}

fn results(items: &[(&str, i32)]) -> Vec<(String, i32)> {
    items.iter().map(|(n, s)| ((*n).to_owned(), *s)).collect()
}

#[test]
fn results_lines_parse_and_skip_what_says_nothing() {
    let got = parse_results(b"# note\n\nfmt 0\nlint  101\ntest -1\n").unwrap();

    assert_eq!(got, results(&[("fmt", 0), ("lint", 101), ("test", -1)]));
}

#[test]
fn a_bad_results_file_is_refused_with_its_line() {
    for (text, line) in [
        ("fmt\n", 1),
        ("fmt zero\n", 1),
        ("ok 0\nfmt 0 1\n", 2),
        ("fmt 99999999999\n", 1),
    ] {
        assert!(
            matches!(parse_results(text.as_bytes()), Err(MakeError::BadResult { line: l }) if l == line),
            "{text}"
        );
    }
    assert!(matches!(
        parse_results(b"fmt 0\nfmt 1\n"),
        Err(MakeError::Duplicate { name }) if name == "fmt"
    ));
}

#[test]
fn the_body_binds_each_result_to_its_entry_as_a_claim() {
    let list = CheckList::parse(LIST).unwrap();
    let rs = results(&[("test", 1), ("fmt", 0)]);

    let body = body(&inputs(&list, &rs)).unwrap();

    assert_eq!(body.list_digest, list.digest);
    let names: Vec<&str> = body.results.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["fmt", "test"]);
    assert_eq!(
        body.results[0].entry_digest,
        list.find("fmt").unwrap().entry_digest
    );
    assert_eq!(body.results[1].exit_status, 1);
    assert!(body.results.iter().all(|r| r.evidence_class == "claim"));
    assert_eq!((body.review, body.follows), (None, None));
}

#[test]
fn the_review_outcome_and_the_earlier_receipt_are_signed_as_given() {
    let list = CheckList::parse(LIST).unwrap();
    let mut i = inputs(&list, &[]);
    i.review = Some(b"all clear\n");
    i.follows = Some(b"earlier");

    let body = body(&i).unwrap();

    let review = body.review.unwrap();
    assert_eq!(review.content, "all clear\n");
    assert_eq!(review.digest, Digest::of(&[b"all clear\n"]));
    assert_eq!(body.follows, Some(Digest::of(&[b"earlier"])));
}

#[test]
fn the_reviewer_definitions_are_bound_by_digest_and_null_when_not_given() {
    let list = CheckList::parse(LIST).unwrap();
    let mut i = inputs(&list, &[]);
    assert_eq!(body(&i).unwrap().reviewer_definitions, None);

    i.reviewer_definitions = Some(b"definitions");

    assert_eq!(
        body(&i).unwrap().reviewer_definitions,
        Some(Digest::of(&[b"definitions"]))
    );
}

#[test]
fn a_result_for_a_check_not_in_the_list_is_an_error() {
    let list = CheckList::parse(LIST).unwrap();
    let rs = results(&[("fmt", 0), ("other", 0)]);

    let e = body(&inputs(&list, &rs)).unwrap_err();

    assert!(matches!(&e, MakeError::NotListed { name } if name == "other"));
    assert!(e.to_string().contains("other"));
}

#[test]
fn a_review_outcome_that_is_not_text_is_an_error() {
    let list = CheckList::parse(LIST).unwrap();
    let mut i = inputs(&list, &[]);
    i.review = Some(b"\xff\xfe");

    assert!(matches!(body(&i), Err(MakeError::ReviewNotText)));
}

#[test]
fn make_signs_and_a_check_of_the_signature_passes() {
    let list = CheckList::parse(LIST).unwrap();
    let rs = results(&[("fmt", 0)]);

    let receipt = make(&device(), &inputs(&list, &rs)).unwrap();

    assert!(receipt.verify().is_ok());
    assert_eq!(receipt.public, device().public());
}

#[test]
fn each_error_has_its_message_and_signing_keeps_its_cause() {
    use std::error::Error as _;

    for (e, want) in [
        (MakeError::BadResult { line: 2 }, "line 2"),
        (MakeError::Duplicate { name: "a".into() }, "a twice"),
        (MakeError::ReviewNotText, "not text"),
    ] {
        assert!(e.to_string().contains(want), "{e}");
        assert!(e.source().is_none());
    }
    let e = MakeError::Sign(KeyError::Malformed("x".into()));
    assert!(e.to_string().starts_with("sign the receipt"));
    assert!(e.source().is_some());
}
