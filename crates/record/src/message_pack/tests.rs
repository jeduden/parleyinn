use std::collections::BTreeMap;
use std::error::Error as _;

use serde::ser::Error as _;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Value, json};

use super::*;
use crate::canonical::MAX_SAFE;

/// A typed value with a field of every shape a hashed type takes.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Probe {
    seq: u64,
    kind: String,
    #[serde(with = "bytes")]
    id: [u8; 2],
    follows: Option<u64>,
    content: Value,
}

fn probe() -> Probe {
    Probe {
        seq: 1,
        kind: "k".into(),
        id: [0xab, 0xcd],
        follows: None,
        // Inserted out of order: with serde_json's preserve_order on,
        // the golden vector below no longer encodes (I10).
        content: json!({"b": -1, "a": [true, "x"]}),
    }
}

/// [`probe`]: a positional array of its five fields.
const GOLDEN: &str = "9501a16bc402abcdc082a16192c3a178a162ff";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// [`GOLDEN`] with its one occurrence of `from` written as `to`.
fn respelled(from: &str, to: &str) -> Vec<u8> {
    assert_eq!(GOLDEN.matches(from).count(), 1, "{from}");
    unhex(&GOLDEN.replacen(from, to, 1))
}

fn refused(hex: &str) -> Error {
    decode::<Value>(&unhex(hex)).unwrap_err()
}

#[test]
fn a_typed_value_encodes_to_its_golden_vector_and_back() {
    assert_eq!(hex(&encode(&probe()).unwrap()), GOLDEN);
    assert_eq!(decode::<Probe>(&unhex(GOLDEN)).unwrap(), probe());
}

#[test]
fn integers_encode_in_their_shortest_form() {
    let values: [i64; 12] = [
        127,
        128,
        256,
        65_536,
        1 << 32,
        MAX_SAFE as i64,
        -32,
        -33,
        -129,
        -32_769,
        -2_147_483_649,
        -(MAX_SAFE as i64),
    ];
    let golden = "9c7fcc80cd0100ce00010000cf0000000100000000cf001fffffffffffff\
                  e0d0dfd1ff7fd2ffff7fffd3ffffffff7fffffffd3ffe0000000000001";

    assert_eq!(hex(&encode(&values).unwrap()), golden);
    assert_eq!(decode::<[i64; 12]>(&unhex(golden)).unwrap(), values);
}

#[test]
fn a_longer_header_than_the_value_needs_is_not_canonical() {
    for bytes in [
        respelled("9501", "95cc01"),
        respelled("9501", "95cf0000000000000001"),
        respelled("a16bc4", "d9016bc4"),
        respelled("c402abcd", "c50002abcd"),
        respelled("9501", "dc000501"),
        respelled("82a161", "de0002a161"),
    ] {
        let error = decode::<Probe>(&bytes).unwrap_err();
        assert!(matches!(error, Error::NotCanonical), "{}", hex(&bytes));
    }
}

#[test]
fn a_struct_written_as_a_map_is_not_canonical() {
    let bytes = rmp_serde::to_vec_named(&Sorted { a: 1, b: 2 }).unwrap();

    let error = decode::<Sorted>(&bytes).unwrap_err();

    assert!(matches!(error, Error::NotCanonical), "{error:?}");
}

#[derive(Debug, Serialize, Deserialize)]
struct Sorted {
    a: u8,
    b: u8,
}

#[test]
fn map_keys_must_be_text_unique_and_in_order() {
    assert!(matches!(refused("82a16201a16101"), Error::UnsortedKeys));
    assert!(matches!(refused("82a16101a16102"), Error::DuplicateKey));
    assert!(matches!(refused("810102"), Error::NonTextKey));
    assert!(matches!(
        encode(&BTreeMap::from([(1u8, 2u8)])),
        Err(Error::NonTextKey)
    ));
    // A map inside a map's value is held to its own order.
    assert!(matches!(
        refused("81a16182a17a01a16102"),
        Error::UnsortedKeys
    ));
    assert!(decode::<Value>(&unhex("82a16181a17a01a16202")).is_ok());
}

#[test]
fn an_unknown_or_absent_field_does_not_fit_the_type() {
    for bytes in [
        respelled("9501", "9601")
            .into_iter()
            .chain([0xc0])
            .collect(),
        unhex("9401a16bc402abcdc0"),
    ] {
        let error = decode::<Probe>(&bytes).unwrap_err();
        assert!(matches!(error, Error::Decode(_)), "{error:?}");
        assert!(error.source().is_some());
    }
}

#[test]
fn an_optional_field_left_out_of_a_map_is_not_canonical() {
    #[derive(Debug, Serialize, Deserialize)]
    struct Optional {
        #[serde(default)]
        a: Option<u8>,
    }

    let error = decode::<Optional>(&unhex("80")).unwrap_err();

    assert!(matches!(error, Error::NotCanonical), "{error:?}");
}

#[test]
fn text_or_an_array_where_bytes_belong_is_refused() {
    for bytes in [
        respelled("c402abcd", "a26162"),
        respelled("c402abcd", "92ccabcccd"),
        respelled("c402abcd", "c401ab"),
    ] {
        let error = decode::<Probe>(&bytes).unwrap_err();
        assert!(matches!(error, Error::Decode(_)), "{}", hex(&bytes));
    }
}

#[test]
fn the_bytes_helper_reads_a_vector_too() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Held(#[serde(with = "bytes")] Vec<u8>);

    let encoded = encode(&Held(vec![1, 2, 3])).unwrap();

    assert_eq!(hex(&encoded), "c403010203");
    assert_eq!(decode::<Held>(&encoded).unwrap(), Held(vec![1, 2, 3]));
}

#[test]
fn bytes_after_the_value_are_refused() {
    assert!(matches!(refused("c0c0"), Error::Trailing));
}

#[test]
fn a_float_is_refused_both_ways() {
    assert!(matches!(refused("ca3f800000"), Error::Float));
    assert!(matches!(refused("91cb3ff0000000000000"), Error::Float));
    assert!(matches!(encode(&json!({"a": 1.0})), Err(Error::Float)));
    assert!(matches!(encode(&1.5_f32), Err(Error::Float)));
}

#[test]
fn an_integer_past_the_safe_integers_is_refused_both_ways() {
    let past = i128::from(MAX_SAFE) + 1;
    for (spelled, n) in [
        ("cf0020000000000000", past),
        ("d3ffe0000000000000", -past),
        ("cfffffffffffffffff", i128::from(u64::MAX)),
    ] {
        assert!(
            matches!(refused(spelled), Error::Integer(got) if got == n),
            "{spelled}"
        );
    }
    for value in [json!({"a": [MAX_SAFE + 1]}), json!(-(MAX_SAFE as i64) - 1)] {
        assert!(matches!(encode(&value), Err(Error::Integer(_))), "{value}");
    }
    let kept = json!([MAX_SAFE, -(MAX_SAFE as i64)]);
    assert_eq!(decode::<Value>(&encode(&kept).unwrap()).unwrap(), kept);
}

#[test]
fn extension_types_and_the_reserved_marker_are_refused() {
    for spelled in ["d40100", "d8", "c70001", "c9"] {
        assert!(matches!(refused(spelled), Error::Extension), "{spelled}");
    }
    assert!(matches!(refused("c1"), Error::Reserved));
}

#[test]
fn input_that_ends_inside_a_value_is_refused() {
    for spelled in [
        "",
        "9201",
        "a26b",
        "cd01",
        "c6ffffffff",
        "ddffffffff",
        "dfffffffff",
    ] {
        assert!(matches!(refused(spelled), Error::Truncated), "{spelled}");
    }
}

#[test]
fn text_that_is_not_utf8_is_refused_with_its_cause() {
    for spelled in ["a1ff", "81a1ff01"] {
        let error = refused(spelled);
        assert!(matches!(error, Error::Utf8(_)), "{spelled}");
        assert!(error.source().is_some());
    }
}

/// `depth` arrays, each holding the next.
fn nested(depth: usize) -> Value {
    (0..depth).fold(Value::Null, |inner, _| json!([inner]))
}

#[test]
fn nesting_past_the_depth_limit_is_refused_both_ways() {
    let deepest = nested(MAX_DEPTH);
    let encoded = encode(&deepest).unwrap();
    assert_eq!(decode::<Value>(&encoded).unwrap(), deepest);

    assert!(matches!(
        encode(&nested(MAX_DEPTH + 1)),
        Err(Error::TooDeep)
    ));
    let mut bytes = vec![0x91; 1 << 20];
    bytes.push(0xc0);
    assert!(matches!(decode::<Value>(&bytes), Err(Error::TooDeep)));
}

#[test]
fn a_value_past_the_size_limit_is_refused_both_ways() {
    #[derive(Debug, Serialize, Deserialize)]
    struct Held(#[serde(with = "bytes")] Vec<u8>);
    // A bin32 header takes five bytes.
    let largest = Held(vec![0; MAX_BYTES - 5]);
    let mut encoded = encode(&largest).unwrap();
    assert_eq!(encoded.len(), MAX_BYTES);
    assert!(decode::<Held>(&encoded).is_ok());

    encoded.push(0);
    assert!(matches!(
        decode::<Held>(&encoded),
        Err(Error::TooLarge(n)) if n == MAX_BYTES + 1
    ));
    assert!(matches!(
        encode(&Held(vec![0; MAX_BYTES - 4])),
        Err(Error::TooLarge(n)) if n == MAX_BYTES + 1
    ));
}

struct Unwritable;

impl Serialize for Unwritable {
    fn serialize<S: Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
        Err(S::Error::custom("no"))
    }
}

#[test]
fn a_value_serde_cannot_write_keeps_its_cause() {
    let error = encode(&Unwritable).unwrap_err();

    assert!(matches!(error, Error::Encode(_)), "{error:?}");
    assert!(error.source().is_some());
}

#[test]
fn every_error_says_why_in_lowercase() {
    assert!(Error::Trailing.source().is_none());
    let utf8 = refused("a1ff");
    let decoding = decode::<u8>(&unhex("c0")).unwrap_err();
    for error in [
        Error::TooLarge(1),
        Error::TooDeep,
        Error::Truncated,
        Error::Trailing,
        Error::Reserved,
        Error::Float,
        Error::Extension,
        Error::Integer(1),
        Error::NonTextKey,
        Error::DuplicateKey,
        Error::UnsortedKeys,
        Error::NotCanonical,
        utf8,
        decoding,
        encode(&Unwritable).unwrap_err(),
    ] {
        let text = error.to_string();
        let why = text.strip_prefix("message pack: ").expect(&text);
        assert!(
            !why.chars().next().is_some_and(char::is_uppercase),
            "{text}"
        );
        assert!(!text.ends_with('.'), "{text}");
    }
}
