use serde_json::json;

use super::*;

pub(crate) fn device() -> DeviceKey {
    DeviceKey::from_seed(&"07".repeat(32)).unwrap()
}

/// The address of event `seq` of a writer.
pub(crate) fn event(seq: u64) -> Address {
    let writer = record::id::WriterId::parse(&Digest::of(&[b"run"]).to_hex()).unwrap();
    Address::new(writer, record::id::Seq::new(seq).unwrap())
}

pub(crate) fn body() -> Body {
    Body {
        commit: "a".repeat(40),
        tree: "b".repeat(40),
        list_digest: Digest::of(&[b"list"]),
        results: vec![
            Outcome {
                name: "fmt".into(),
                entry_digest: Digest::of(&[b"entry"]),
                passed: true,
                tree: None,
                evidence_class: CLAIM.into(),
                origin: Origin::Fresh,
                address: event(4),
            },
            Outcome {
                name: "lint".into(),
                entry_digest: Digest::of(&[b"lint"]),
                passed: false,
                tree: Some("b".repeat(40)),
                evidence_class: OWN_CHECK.into(),
                origin: Origin::Reused,
                address: event(9),
            },
        ],
        review: Some(Review {
            digest: Digest::of(&[b"review"]),
            content: "no findings".into(),
        }),
        reviewer_definitions: Some(Digest::of(&[b"definitions"])),
        follows: Some(Digest::of(&[b"earlier"])),
        executable: Digest::of(&[b"exe"]),
    }
}

fn bytes(receipt: &Receipt) -> Vec<u8> {
    serde_json::to_vec(&receipt.to_value()).unwrap()
}

#[test]
fn a_signed_receipt_round_trips_and_verifies() {
    let receipt = Receipt::sign(&device(), body()).unwrap();

    let parsed = Receipt::parse(&bytes(&receipt)).unwrap();

    assert_eq!(parsed, receipt);
    assert!(parsed.verify().is_ok());
    assert_eq!(parsed.public, device().public());
}

#[test]
fn a_receipt_without_a_review_or_an_earlier_receipt_round_trips() {
    let mut b = body();
    b.review = None;
    b.follows = None;
    let receipt = Receipt::sign(&device(), b).unwrap();

    let parsed = Receipt::parse(&bytes(&receipt)).unwrap();

    assert_eq!(parsed, receipt);
    assert_eq!(parsed.body.to_value()["review"], json!(null));
    assert_eq!(parsed.body.to_value()["follows"], json!(null));
}

#[test]
fn a_receipt_with_one_changed_byte_never_checks_out() {
    let receipt = Receipt::sign(&device(), body()).unwrap();
    let good = bytes(&receipt);

    for i in 0..good.len() {
        let mut bad = good.clone();
        bad[i] ^= 1;
        let passes = Receipt::parse(&bad).is_ok_and(|r| r.verify().is_ok());
        assert!(!passes, "byte {i} changed and the receipt still checks out");
    }
}

#[test]
fn a_signature_of_another_kind_does_not_verify() {
    let key = device();
    let b = body();
    let mut receipt = Receipt::sign(&key, b.clone()).unwrap();
    receipt.signature = key.sign(SignatureKind::KeyEvent, &b.to_value()).unwrap();

    assert!(matches!(
        receipt.verify(),
        Err(KeyError::Signature(SignatureKind::ResultReceipt))
    ));
}

#[test]
fn a_body_that_cannot_be_encoded_is_not_signed() {
    let mut b = body();
    b.results[0].name = "x".into();
    let mut value = b.to_value();
    value["format"] = json!(0.5);

    assert!(device().sign(SignatureKind::ResultReceipt, &value).is_err());
}

fn receipt_value() -> Value {
    Receipt::sign(&device(), body()).unwrap().to_value()
}

fn parse(value: &Value) -> Result<Receipt, ReceiptError> {
    Receipt::parse(&serde_json::to_vec(value).unwrap())
}

fn malformed_with(value: &Value, want: &str) {
    let e = parse(value).unwrap_err();
    assert!(e.to_string().starts_with("malformed receipt"), "{e}");
    assert!(e.to_string().contains(want), "{e}");
}

#[test]
fn the_schema_refuses_what_it_does_not_name() {
    let mut v = receipt_value();
    v["extra"] = json!(1);
    malformed_with(&v, "unknown field extra");

    let mut v = receipt_value();
    v["body"]["extra"] = json!(1);
    malformed_with(&v, "body has an unknown field");

    let mut v = receipt_value();
    v["body"]["results"][0]["extra"] = json!(1);
    malformed_with(&v, "result has an unknown field");

    let mut v = receipt_value();
    v["body"]["review"]["extra"] = json!(1);
    malformed_with(&v, "review has an unknown field");
}

#[test]
fn the_schema_refuses_a_missing_or_mistyped_field() {
    for (path, value, want) in [
        ("format", json!(1), "format version"),
        ("format", json!("1"), "format version"),
        ("commit", json!(1), "commit is not text"),
        ("tree", json!(null), "tree is not text"),
        ("list_digest", json!("zz"), "list_digest"),
        ("results", json!("x"), "results is not a list"),
        ("results", json!([1]), "result is not an object"),
        ("review", json!(1), "review is not an object"),
        ("follows", json!(1), "follows is not text"),
        ("executable", json!("ab"), "executable"),
    ] {
        let mut v = receipt_value();
        v["body"][path] = value;
        malformed_with(&v, want);
    }
    let mut v = receipt_value();
    v["body"].as_object_mut().unwrap().remove("tree");
    malformed_with(&v, "body has no tree");
}

#[test]
fn a_result_and_a_review_are_held_to_their_types() {
    for (field, value, want) in [
        ("passed", json!(0), "passed is not true or false"),
        ("tree", json!(1), "tree is not text"),
        (
            "tree",
            json!("B".repeat(40)),
            "not a Git object id or unbound",
        ),
        ("tree", json!("Unbound"), "not a Git object id or unbound"),
        ("origin", json!("copied"), "origin is not fresh or reused"),
        (
            "address",
            json!("x"),
            "a result's address is not <writer id>:<seq>",
        ),
        (
            "address",
            json!(format!("{}:04", event(4).writer)),
            "<writer id>:<seq>",
        ),
        (
            "address",
            json!(
                event(4).full(&record::id::RoomId::parse(&Digest::of(&[b"r"]).to_hex()).unwrap())
            ),
            "<writer id>:<seq>",
        ),
        ("name", json!(3), "name is not text"),
        ("entry_digest", json!("q"), "entry_digest"),
        ("evidence_class", json!(null), "evidence_class"),
    ] {
        let mut v = receipt_value();
        v["body"]["results"][0][field] = value;
        malformed_with(&v, want);
    }
    let mut v = receipt_value();
    v["body"]["review"]["content"] = json!(7);
    malformed_with(&v, "content is not text");
}

#[test]
fn the_envelope_is_held_to_its_shape() {
    malformed_with(&json!([1]), "receipt is not an object");
    let mut v = receipt_value();
    v["public_key"] = json!("abc");
    malformed_with(&v, "public key");
    let mut v = receipt_value();
    v["signature"] = json!("abc");
    malformed_with(&v, "signature");
    let mut v = receipt_value();
    v.as_object_mut().unwrap().remove("signature");
    malformed_with(&v, "receipt has no signature");
    assert!(matches!(
        Receipt::parse(b"{not json"),
        Err(ReceiptError::Json(_))
    ));
}

#[test]
fn a_receipt_over_the_cap_is_refused_before_it_is_read() {
    let big = vec![b' '; MAX_SIZE + 1];

    let e = Receipt::parse(&big).unwrap_err();

    assert!(matches!(e, ReceiptError::Oversize { size } if size == MAX_SIZE + 1));
    assert!(e.to_string().contains("over the 1048576 byte cap"));
}

#[test]
fn a_receipt_error_keeps_its_cause_where_it_has_one() {
    use std::error::Error as _;
    let mut v = receipt_value();
    v["body"]["list_digest"] = json!("zz");
    let hex = parse(&v).unwrap_err();
    let mut v = receipt_value();
    v["signature"] = json!("abc");
    let key = parse(&v).unwrap_err();
    let json = Receipt::parse(b"{").unwrap_err();
    let plain = parse(&json!([])).unwrap_err();
    let big = Receipt::parse(&vec![b' '; MAX_SIZE + 1]).unwrap_err();

    assert!(matches!(hex, ReceiptError::Hex { .. }));
    assert!(matches!(key, ReceiptError::Key(_)));
    for e in [&hex, &key, &json] {
        assert!(e.source().is_some(), "{e}");
    }
    for e in [&plain, &big] {
        assert!(e.source().is_none(), "{e}");
    }
}

#[test]
fn a_field_named_twice_is_refused_whatever_its_depth() {
    let good = serde_json::to_string(&receipt_value()).unwrap();
    let top = good.replacen("{\"body\"", "{\"signature\":\"x\",\"body\"", 1);
    let deep = good.replacen("\"name\":\"fmt\"", "\"name\":\"fmt\",\"name\":\"lint\"", 1);
    let escaped = good.replacen("{\"body\"", "{\"b\\u006fdy\":1,\"body\"", 1);

    for bad in [top, deep, escaped] {
        let e = Receipt::parse(bad.as_bytes()).unwrap_err();
        assert!(e.to_string().contains("repeats a field"), "{e}");
    }
    assert!(Receipt::parse(good.as_bytes()).is_ok());
}

#[test]
fn the_same_name_in_two_objects_and_text_that_looks_like_json_is_not_a_repeat() {
    assert!(!has_duplicate_key(
        br#"{"a":[{"a":1},{"a":2}],"b":{"a":"{\"a\":1,\"a\":2}"}}"#
    ));
    assert!(has_duplicate_key(br#"{"a":1,"b":[1,2],"a":2}"#));
}

#[test]
fn a_field_name_outside_any_object_repeats_nothing() {
    assert!(!repeats(&mut [], b"\"a\""));
    assert!(!repeats(&mut [None], b"\"a\""));
}

#[test]
fn a_result_carries_its_tree_origin_and_address_as_text() {
    let value = body().to_value();

    let [fmt, lint] = [&value["results"][0], &value["results"][1]];
    assert_eq!(fmt["tree"], "unbound");
    assert_eq!(fmt["origin"], "fresh");
    assert_eq!(fmt["passed"], true);
    assert_eq!(fmt["address"], event(4).to_string());
    assert_eq!(lint["tree"], "b".repeat(40));
    assert_eq!(lint["origin"], "reused");
    assert_eq!(value["format"], 2);
    assert!(value["results"][0].get("exit_status").is_none());
}

#[test]
fn an_object_id_is_40_or_64_lowercase_hex_digits() {
    assert!(object_id(&"a".repeat(40)));
    assert!(object_id(&"0".repeat(64)));
    for bad in [
        "a".repeat(39),
        "a".repeat(41),
        "A".repeat(40),
        "g".repeat(40),
    ] {
        assert!(!object_id(&bad), "{bad}");
    }
}
