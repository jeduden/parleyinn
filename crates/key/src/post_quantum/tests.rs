use std::mem::MaybeUninit;

use ml_dsa::{ExpandedSigningKey, ExpandedSigningKeyBytes, MlDsa87};
use serde_json::Value;

use super::*;
use crate::random::Counted;

/// NIST's ACVP vectors for FIPS 204; the file names their source.
const VECTORS: &str = include_str!("../../../../testdata/nist-acvp/ml-dsa-87.json");

fn cases(mode: &str) -> Vec<Value> {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    let cases = vectors[mode].as_array().unwrap().clone();
    assert!(!cases.is_empty(), "no published {mode} cases");
    cases
}

fn bytes(case: &Value, field: &str) -> Vec<u8> {
    let text = case[field].as_str().unwrap();
    assert_eq!(text.len() % 2, 0);
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

#[test]
fn a_key_signs_what_its_public_half_verifies() {
    let key = PostQuantumKey::mint(&mut Counted::default()).unwrap();
    let public = key.public();

    let signature = key.sign(b"a body").unwrap();

    assert!(verifies(&public, b"a body", &signature));
}

#[test]
fn an_altered_message_or_signature_or_another_key_does_not_verify() {
    let mut entropy = Counted::default();
    let key = PostQuantumKey::mint(&mut entropy).unwrap();
    let other = PostQuantumKey::mint(&mut entropy).unwrap();
    let signature = key.sign(b"a body").unwrap();

    assert!(!verifies(&key.public(), b"a bodz", &signature));
    assert!(!verifies(&other.public(), b"a body", &signature));
    for at in [0, signature.len() / 2, signature.len() - 1] {
        let mut altered = signature;
        altered[at] ^= 1;
        assert!(!verifies(&key.public(), b"a body", &altered), "byte {at}");
    }
}

#[test]
fn a_key_is_its_seed_and_signs_the_same_message_alike() {
    let key = PostQuantumKey::mint(&mut Counted::default()).unwrap();
    let again = PostQuantumKey::from_seed([1; 32]);

    assert_eq!(key.public(), again.public());
    assert_eq!(key.sign(b"x").unwrap(), again.sign(b"x").unwrap());
}

#[test]
fn a_failing_random_source_mints_no_key() {
    struct Dry;
    impl Entropy for Dry {
        fn fill<'b>(&mut self, _: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], KeyError> {
            Err(KeyError::Entropy("dry".into()))
        }
    }

    assert!(matches!(
        PostQuantumKey::mint(&mut Dry),
        Err(KeyError::Entropy(_))
    ));
}

#[test]
fn the_public_key_of_a_seed_is_the_published_one() {
    for case in cases("keyGen") {
        let seed = bytes(&case, "seed").try_into().unwrap();

        let public = PostQuantumKey::from_seed(seed).public();

        assert_eq!(public.to_vec(), bytes(&case, "pk"), "tcId {}", case["tcId"]);
    }
}

#[test]
fn verification_accepts_and_refuses_as_the_published_cases_say() {
    let cases = cases("sigVer");
    assert!(cases.iter().any(|c| c["testPassed"] == true));
    assert!(cases.iter().any(|c| c["testPassed"] == false));
    for case in cases {
        let public = bytes(&case, "pk").try_into().unwrap();
        let signature = bytes(&case, "signature").try_into().unwrap();

        let got = verifies_in(
            &public,
            &bytes(&case, "context"),
            &bytes(&case, "message"),
            &signature,
        );

        assert_eq!(case["testPassed"], got, "tcId {}", case["tcId"]);
    }
}

/// The published signing cases give an expanded secret key, which
/// `ParleyInn` never keeps, so they hold the crate's deterministic
/// signing alone.
#[test]
fn deterministic_signing_makes_the_published_signatures() {
    for case in cases("sigGen") {
        let encoded = bytes(&case, "sk");
        let encoded = ExpandedSigningKeyBytes::<MlDsa87>::try_from(encoded.as_slice()).unwrap();
        #[expect(
            deprecated,
            reason = "the published cases give no seed, only the expanded key"
        )]
        let key = ExpandedSigningKey::<MlDsa87>::from_expanded(&encoded);
        let (message, context) = (bytes(&case, "message"), bytes(&case, "context"));

        let signature = key.sign_deterministic(&message, &context).unwrap();

        assert_eq!(
            signature.encode().to_vec(),
            bytes(&case, "signature"),
            "tcId {}",
            case["tcId"]
        );
    }
}
