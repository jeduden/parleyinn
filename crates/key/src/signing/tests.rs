use super::*;
use crate::algorithm::SignatureAlgorithm;
use crate::random::Counted;
use serde_json::json;

#[test]
fn each_kind_of_key_mints_its_own_key_and_shows_its_public_half() {
    let mut e = Counted::default();
    let device = DeviceKey::mint(&mut e).unwrap();
    let seat = SeatKey::mint(&mut e).unwrap();
    let recovery = RecoveryKey::mint(&mut e).unwrap();

    assert_ne!(device.public(), seat.public());
    assert_ne!(seat.public(), recovery.public());
    assert_eq!(
        format!("{device:?}"),
        format!("DeviceKey({})", device.public())
    );
    assert_eq!(format!("{seat:?}"), format!("SeatKey({})", seat.public()));
    assert_eq!(
        format!("{recovery:?}"),
        format!("RecoveryKey({})", recovery.public())
    );
}

#[test]
fn a_key_round_trips_through_its_seed() {
    let key = SeatKey::mint(&mut Counted::default()).unwrap();

    let again = SeatKey::from_seed(&key.seed_text()).unwrap();

    assert_eq!(again.public(), key.public());
    assert!(matches!(
        SeatKey::from_seed("ed25519:zz"),
        Err(KeyError::Malformed(_))
    ));
    assert!(
        DeviceKey::from_seed(
            &DeviceKey::mint(&mut Counted::default())
                .unwrap()
                .seed_text()
        )
        .is_ok()
    );
    assert!(
        RecoveryKey::from_seed(
            &RecoveryKey::mint(&mut Counted::default())
                .unwrap()
                .seed_text()
        )
        .is_ok()
    );
}

#[test]
fn a_signature_verifies_only_for_its_kind_body_and_key() {
    let mut e = Counted::default();
    let key = DeviceKey::mint(&mut e).unwrap();
    let other = DeviceKey::mint(&mut e).unwrap();
    let body = json!({"a": 1});

    let sig = key.sign(SignatureKind::KeyEvent, &body).unwrap();

    assert!(verify(&key.public(), SignatureKind::KeyEvent, &body, &[sig]).is_ok());
    for (public, kind, body) in [
        (key.public(), SignatureKind::SeatCertificate, body.clone()),
        (key.public(), SignatureKind::KeyEvent, json!({"a": 2})),
        (other.public(), SignatureKind::KeyEvent, body.clone()),
    ] {
        assert!(matches!(
            verify(&public, kind, &body, &[sig]),
            Err(KeyError::Signature(k)) if k == kind
        ));
    }
}

#[test]
fn a_body_without_a_canonical_encoding_is_refused() {
    let key = SeatKey::mint(&mut Counted::default()).unwrap();
    let body = json!(0.5);

    assert!(matches!(
        key.sign(SignatureKind::KeyEvent, &body),
        Err(KeyError::Encoding(_))
    ));
    let sig = key.sign(SignatureKind::KeyEvent, &json!(1)).unwrap();
    assert!(matches!(
        verify(&key.public(), SignatureKind::KeyEvent, &body, &[sig]),
        Err(KeyError::Encoding(_))
    ));
}

#[test]
fn signature_kinds_have_their_names() {
    assert_eq!(SignatureKind::KeyEvent.as_str(), "key_event");
    assert_eq!(SignatureKind::SeatCertificate.as_str(), "seat_certificate");
    assert_eq!(SignatureKind::ResultReceipt.as_str(), "result_receipt");
}

#[test]
fn a_result_receipt_signature_never_verifies_as_another_kind() {
    let key = DeviceKey::mint(&mut Counted::default()).unwrap();
    let body = json!({"a": 1});
    let sig = key.sign(SignatureKind::ResultReceipt, &body).unwrap();

    assert!(verify(&key.public(), SignatureKind::ResultReceipt, &body, &[sig]).is_ok());
    for kind in [SignatureKind::KeyEvent, SignatureKind::SeatCertificate] {
        assert!(verify(&key.public(), kind, &body, &[sig]).is_err());
    }
}

#[test]
fn public_keys_and_signatures_are_stored_tagged_and_round_trip() {
    let key = SeatKey::mint(&mut Counted::default()).unwrap();
    let public = key.public();
    let sig = key.sign(SignatureKind::KeyEvent, &json!(1)).unwrap();

    assert!(public.to_string().starts_with("ed25519:"));
    assert!(sig.to_string().starts_with("ed25519:"));
    assert!(key.seed_text().starts_with("ed25519:"));
    assert_eq!(public.algorithm(), SignatureAlgorithm::Ed25519);
    assert_eq!(PublicKey::parse(&public.to_string()).unwrap(), public);
    assert_eq!(PublicKey::from_hex(&public.to_hex()).unwrap(), public);
    assert_eq!(format!("{public:?}"), format!("PublicKey({public})"));
    assert_eq!(
        public.fingerprint(),
        record::digest::Digest::of(&[
            b"parinn key fingerprint v1\0",
            public.to_string().as_bytes()
        ])
    );
    assert_eq!(Signature::parse(&sig.to_string()).unwrap(), sig);
    assert_eq!(Signature::from_hex(&sig.to_hex()).unwrap(), sig);
    assert_eq!(format!("{sig:?}"), format!("Signature({sig})"));
}

#[test]
fn an_untagged_key_signature_or_seed_is_refused() {
    let key = SeatKey::mint(&mut Counted::default()).unwrap();
    let sig = key.sign(SignatureKind::KeyEvent, &json!(1)).unwrap();

    for refused in [
        PublicKey::parse(&key.public().to_hex()).map(drop),
        Signature::parse(&sig.to_hex()).map(drop),
        SeatKey::from_seed(&"22".repeat(32)).map(drop),
    ] {
        assert!(matches!(refused, Err(KeyError::Untagged(_))), "{refused:?}");
    }
}

#[test]
fn text_that_is_no_hex_is_malformed() {
    // A two-byte character where the signature is split into halves.
    let split = format!("{}é{}", "0".repeat(63), "0".repeat(63));
    assert!(matches!(
        Signature::from_hex(&split),
        Err(KeyError::Malformed(_))
    ));
    assert!(matches!(
        PublicKey::from_hex("zz"),
        Err(KeyError::Malformed(_))
    ));
    assert!(matches!(
        Signature::from_hex("zz"),
        Err(KeyError::Malformed(_))
    ));
    assert!(matches!(
        Signature::from_hex(&"g".repeat(128)),
        Err(KeyError::Malformed(_))
    ));
}

#[test]
fn a_signature_list_holds_exactly_the_keys_algorithm_set() {
    let key = DeviceKey::mint(&mut Counted::default()).unwrap();
    let (public, body) = (key.public(), json!(1));
    let sig = key.sign(SignatureKind::KeyEvent, &body).unwrap();
    let check = |list: &[Signature]| verify(&public, SignatureKind::KeyEvent, &body, list);

    assert!(matches!(
        check(&[]),
        Err(KeyError::MissingSignature {
            algorithm: SignatureAlgorithm::Ed25519,
            ..
        })
    ));
    assert_eq!(
        check(&[sig, sig]).unwrap_err().to_string(),
        "malformed signature list: more signatures than its key's set names"
    );
}

#[test]
fn the_signed_bytes_name_the_algorithm_set_but_a_receipts_do_not() {
    let set = [SignatureAlgorithm::Ed25519, SignatureAlgorithm::MlDsa87];
    let body = json!(1);

    assert_eq!(
        message(&set, SignatureKind::KeyEvent, &body).unwrap(),
        b"parinn signature v2\0ed25519,ml-dsa-87\0key_event\x001"
    );
    assert_eq!(
        message(&set, SignatureKind::ResultReceipt, &body).unwrap(),
        b"parinn signature v1\0result_receipt\x001"
    );
}

#[test]
fn a_public_key_off_the_curve_verifies_nothing() {
    let key = SeatKey::mint(&mut Counted::default()).unwrap();
    let sig = key.sign(SignatureKind::KeyEvent, &json!(1)).unwrap();
    // The y coordinate 2 has no point on edwards25519.
    let mut bytes = [0u8; 32];
    bytes[0] = 2;

    assert!(matches!(
        verify(
            &PublicKey::from_bytes(bytes),
            SignatureKind::KeyEvent,
            &json!(1),
            &[sig]
        ),
        Err(KeyError::Signature(SignatureKind::KeyEvent))
    ));
}

#[test]
fn errors_explain_themselves() {
    assert_eq!(
        KeyError::Entropy("x".into()).to_string(),
        "draw random bytes: x"
    );
    assert_eq!(
        KeyError::Signature(SignatureKind::SeatCertificate).to_string(),
        "a seat_certificate signature does not verify"
    );
    assert_eq!(KeyError::Malformed("y".into()).to_string(), "malformed y");
    let missing = KeyError::MissingSignature {
        kind: SignatureKind::KeyEvent,
        algorithm: SignatureAlgorithm::Ed25519,
    };
    assert_eq!(
        missing.to_string(),
        "a key_event signature list lacks ed25519"
    );
    assert_eq!(
        KeyError::UnimplementedAlgorithm(SignatureAlgorithm::MlDsa87).to_string(),
        "signature algorithm ml-dsa-87 is not implemented"
    );
    let field = missing.in_field("signatures", |e| e);
    assert_eq!(
        field.to_string(),
        "signatures: a key_event signature list lacks ed25519"
    );
    assert_eq!(
        std::error::Error::source(&field).unwrap().to_string(),
        "a key_event signature list lacks ed25519"
    );
    let enc = record::canonical::Error::Number("0.5".into());
    assert_eq!(KeyError::Encoding(enc.clone()).to_string(), enc.to_string());
    assert!(std::error::Error::source(&KeyError::Encoding(enc)).is_some());
    assert!(std::error::Error::source(&KeyError::Malformed("y".into())).is_none());
}

#[test]
fn a_derived_secret_is_the_keys_own_and_each_label_has_its_own() {
    let key = DeviceKey::mint(&mut Counted::default()).unwrap();
    let again = DeviceKey::from_seed(&key.seed_text()).unwrap();
    let other = DeviceKey::from_seed(&format!("ed25519:{}", "22".repeat(32))).unwrap();

    assert_eq!(key.derive_secret(b"a"), again.derive_secret(b"a"));
    assert_ne!(key.derive_secret(b"a"), key.derive_secret(b"b"));
    assert_ne!(key.derive_secret(b"a"), other.derive_secret(b"a"));
    assert_ne!(&key.derive_secret(b"a"), key.public().as_bytes());
}
