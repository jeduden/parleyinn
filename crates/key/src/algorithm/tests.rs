use super::*;

const NAMED: [(SignatureAlgorithm, &str); 3] = [
    (SignatureAlgorithm::Ed25519, "ed25519"),
    (SignatureAlgorithm::MlDsa87, "ml-dsa-87"),
    (SignatureAlgorithm::SlhDsa128s, "slh-dsa-128s"),
];

#[test]
fn the_registry_is_closed_and_names_each_signature_algorithm() {
    for (algorithm, name) in NAMED {
        assert_eq!(algorithm.as_str(), name);
        assert_eq!(SignatureAlgorithm::parse(name), Some(algorithm));
    }
    assert_eq!(SignatureAlgorithm::parse("rsa"), None);
}

#[test]
fn a_tagged_text_is_split_from_its_tag() {
    assert_eq!(untag("public key", "ed25519:ab").unwrap(), "ab");
    assert_eq!(tag(SignatureAlgorithm::Ed25519, "ab"), "ed25519:ab");
}

#[test]
fn an_untagged_unknown_or_unimplemented_algorithm_is_refused() {
    let refused = |text: &str| untag("public key", text).unwrap_err();

    assert!(matches!(refused("ab"), KeyError::Untagged("public key")));
    assert!(matches!(refused("rsa:ab"), KeyError::UnknownAlgorithm(t) if t == "rsa"));
    for algorithm in [SignatureAlgorithm::MlDsa87, SignatureAlgorithm::SlhDsa128s] {
        assert!(matches!(
            refused(&tag(algorithm, "ab")),
            KeyError::UnimplementedAlgorithm(a) if a == algorithm
        ));
    }
    for text in ["ab", "rsa:ab", "ml-dsa-87:ab"] {
        assert!(refused(text).is_algorithm_refusal(), "{text}");
    }
    assert!(!KeyError::Malformed("x".into()).is_algorithm_refusal());
}

#[test]
fn a_refusal_shows_no_more_than_the_start_of_an_unknown_tag() {
    let long = format!("{}\u{1b}:ab", "a".repeat(100));

    let shown = untag("signature", &long).unwrap_err().to_string();

    assert!(shown.len() < 120, "{shown}");
    assert!(!shown.contains('\u{1b}'), "{shown}");
}

#[test]
fn an_older_format_says_to_move_the_home_aside() {
    assert_eq!(
        untag("signature", "ab").unwrap_err().to_string(),
        "untagged signature: it names no signature algorithm, as an older format does not; \
         move the parinn home aside and regenerate it"
    );
}
