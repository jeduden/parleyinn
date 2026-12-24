use key::key_event::KeyEvent;
use key::random::OsEntropy;
use key::recovery_key::RecoveryKey;
use record::commitment::CommitmentKey;
use record::event::{EventKind, Provenance};
use serde_json::json;
use store::NewEvent;

use crate::verify::tests::fixture;
use crate::verify::{VerifyError, verify};

#[test]
fn an_untagged_key_or_a_stripped_signature_list_in_a_certificate_is_refused() {
    let f = fixture();
    let untagged = f.ingest.certificate["seat_key"]
        .as_str()
        .unwrap()
        .replace("ed25519:", "");
    for (field, bad, cause) in [
        (
            "seat_key",
            json!(untagged),
            "seat_key: untagged public key: it names no signature algorithm, as an older format \
             does not; move the parinn home aside and regenerate it",
        ),
        (
            "signatures",
            json!([]),
            "a seat_certificate signature list lacks ed25519",
        ),
    ] {
        let mut cert = f.ingest.certificate.clone();
        cert[field] = bad;
        f.sql(&format!(
            "UPDATE seats SET certificate = '{cert}' WHERE writer = '{}'",
            f.ingest.writer
        ));

        let err = verify(&f.store, &f.node.device().public()).unwrap_err();

        assert_eq!((err.class(), err.check()), ("seat", "hash chain"), "{err}");
        assert_eq!(err.address(), None);
        assert!(matches!(err, VerifyError::Algorithm { .. }), "{err}");
        assert_eq!(
            err.to_string(),
            format!(
                "writer {}: its seat certificate is refused: {cause}",
                f.ingest.writer
            )
        );
        let kept = std::error::Error::source(&err).unwrap();
        assert_eq!(kept.to_string(), cause);
    }
}

#[test]
fn a_key_event_with_an_untagged_signature_is_refused_naming_its_address() {
    let mut f = fixture();
    let device = f.node.device_writer();
    let recovery = RecoveryKey::mint(&mut OsEntropy).unwrap();
    let event = KeyEvent::minted(f.node.device(), recovery.public()).unwrap();
    let mut content = event.to_value();
    content["signatures"] = json!([event.signatures[0].to_hex()]);
    f.store
        .append(
            device,
            &[NewEvent {
                kind: EventKind::KeyEvent,
                provenance: Provenance::Structural,
                content,
                commitment_key: CommitmentKey::from_bytes([1; 32]),
                transcript_timestamp: None,
            }],
        )
        .unwrap();

    let err = verify(&f.store, &f.node.device().public()).unwrap_err();

    assert_eq!(err.class(), "key_event");
    let at = err.address().unwrap().to_owned();
    assert!(
        err.to_string()
            .starts_with(&format!("the key event at {at} is refused: signatures: ")),
        "{err}"
    );
}

#[test]
fn a_key_event_of_another_key_than_the_seats_device_key_is_not_held_to_it() {
    let mut f = fixture();
    let other = key::signing::DeviceKey::mint(&mut OsEntropy).unwrap();
    let recovery = RecoveryKey::mint(&mut OsEntropy).unwrap();
    let event = KeyEvent::minted(&other, recovery.public()).unwrap();
    f.store
        .append(
            f.node.device_writer(),
            &[NewEvent {
                kind: EventKind::KeyEvent,
                provenance: Provenance::Structural,
                content: event.to_value(),
                commitment_key: CommitmentKey::from_bytes([1; 32]),
                transcript_timestamp: None,
            }],
        )
        .unwrap();

    assert!(verify(&f.store, &f.node.device().public()).is_ok());
}

#[test]
fn a_minted_key_event_that_commits_to_a_classical_recovery_key_is_refused() {
    let mut f = fixture();
    let recovery = RecoveryKey::mint(&mut OsEntropy).unwrap();
    let mut content = KeyEvent::minted(f.node.device(), recovery.public())
        .unwrap()
        .to_value();
    // An older format's digest: a bare SHA-256 of one public key, in a
    // field `recovery`.
    content.as_object_mut().unwrap().remove("recovery_key");
    content["recovery"] = json!("a".repeat(64));
    f.store
        .append(
            f.node.device_writer(),
            &[NewEvent {
                kind: EventKind::KeyEvent,
                provenance: Provenance::Structural,
                content,
                commitment_key: CommitmentKey::from_bytes([1; 32]),
                transcript_timestamp: None,
            }],
        )
        .unwrap();

    let err = verify(&f.store, &f.node.device().public()).unwrap_err();

    assert_eq!(err.class(), "key_event");
    assert!(matches!(err, VerifyError::Algorithm { .. }), "{err}");
    assert_eq!(
        err.to_string(),
        format!(
            "the key event at {} is refused: recovery_key: a recovery key digest names no \
             algorithm set, as an older format's does not; move the parinn home aside and \
             regenerate it",
            err.address().unwrap()
        )
    );
}
