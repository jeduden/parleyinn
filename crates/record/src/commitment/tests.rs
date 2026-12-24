use super::*;
use serde_json::json;

#[test]
fn commit_is_hmac_sha384_over_the_canonical_content_under_the_commitment_key() {
    let key = CommitmentKey::from_bytes([3; 32]);
    let content = json!({"text": "hello", "line": 1});

    let c = commit(&key, &content).unwrap();

    let canonical = crate::canonical::encode(&content).unwrap();
    assert_eq!(
        c.digest(),
        &hmac_sha384(&[3; 32], &[b"parinn commitment v1\0", canonical.as_bytes()])
    );
}

#[test]
fn a_commitment_binds_the_content_and_hides_it_behind_the_key() {
    let (a, b) = (
        CommitmentKey::from_bytes([1; 32]),
        CommitmentKey::from_bytes([2; 32]),
    );
    let content = json!({"text": "x"});

    assert_ne!(commit(&a, &content), commit(&b, &content));
    assert_ne!(commit(&a, &content), commit(&a, &json!({"text": "y"})));
    assert_eq!(commit(&a, &content), commit(&a, &json!({"text": "x"})));
}

#[test]
fn content_with_a_number_canonical_encoding_refuses_is_refused() {
    let key = CommitmentKey::from_bytes([1; 32]);

    assert!(commit(&key, &json!({"x": 0.5})).is_err());
}

#[test]
fn keys_and_commitments_round_trip_through_hex_and_a_key_never_shows_in_debug() {
    let key = CommitmentKey::from_bytes([0xab; 32]);
    let c = commit(&key, &json!(1)).unwrap();

    assert_eq!(CommitmentKey::from_hex(&key.to_hex()), Ok(key.clone()));
    assert_eq!(key.as_bytes(), &[0xab; 32]);
    assert_eq!(format!("{key:?}"), "CommitmentKey(..)");
    assert_eq!(Commitment::from_text(&c.to_string()), Ok(c));
    assert_eq!(Commitment::from_digest(*c.digest()), c);
    assert_eq!(format!("{c:?}"), format!("Commitment({c})"));
    assert!(CommitmentKey::from_hex("zz").is_err());
}

#[test]
fn a_commitment_to_an_encoding_equals_the_commitment_to_its_content() {
    let key = CommitmentKey::from_bytes([3; 32]);
    let content = json!({"text": "hello", "line": 1});
    let canonical = crate::canonical::encode(&content).unwrap();

    assert_eq!(
        commit_encoded(&key, &canonical),
        commit(&key, &content).unwrap()
    );
}

#[test]
fn a_commitment_reads_as_sha384_and_96_hex_digits() {
    let text = commit(&CommitmentKey::from_bytes([1; 32]), &json!(1))
        .unwrap()
        .to_string();

    let hex = text.strip_prefix("sha384:").unwrap();
    assert_eq!(hex.len(), 96);
    assert!(hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
}

#[test]
fn a_commitment_taken_a_piece_at_a_time_is_that_of_the_whole() {
    let key = CommitmentKey::from_bytes([7; 32]);
    let canonical = r#"{"line":1,"text":"é and more"}"#;

    let mut piecewise = Committing::new(&key);
    for piece in [&canonical[..3], "", &canonical[3..]] {
        piecewise.update(piece);
    }

    assert_eq!(piecewise.finish(), commit_encoded(&key, canonical));
}
