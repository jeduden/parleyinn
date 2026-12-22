use super::*;
use crate::random::Counted;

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
        fn fill(&mut self, _: &mut [u8]) -> Result<(), KeyError> {
            Err(KeyError::Entropy("dry".into()))
        }
    }

    assert!(matches!(
        PostQuantumKey::mint(&mut Dry),
        Err(KeyError::Entropy(_))
    ));
}
