//! The void key events `parinn verify` fails on (PRV-12, PRV-18).

use super::*;
use key::key_event::KeyEvent;

/// A `minted` of `device`, committing to a fresh recovery key.
fn minted(device: &DeviceKey) -> KeyEvent {
    let recovery = RecoveryKey::mint(&mut OsEntropy).unwrap();
    KeyEvent::minted(device, recovery.public()).unwrap()
}

/// What `verify` says once `writer` holds a structural key event of
/// `content` after its other events: the failure and that event's full
/// address.
fn refused(f: &mut Fixture, writer: WriterId, content: Value) -> (VerifyError, String) {
    let event = NewEvent {
        kind: EventKind::KeyEvent,
        provenance: Provenance::Structural,
        content,
        commitment_key: CommitmentKey::from_bytes([1; 32]),
        transcript_timestamp: None,
    };
    f.store.append(writer, &[event]).unwrap();
    let log = f.store.log(writer).unwrap();
    let at = log.last().unwrap().link.header.address;
    let err = verify(&f.store, &f.node.device().public()).unwrap_err();

    (err, at.full(&f.node.personal_room()))
}

/// Checks that `err` names the key event at `at` as failing for `why`.
fn assert_void((err, at): (VerifyError, String), why: &str) {
    assert_eq!((err.class(), err.check()), ("key_event", "hash chain"));
    assert_eq!(err.address(), Some(at.as_str()));
    let said = err.to_string();
    assert!(
        said.starts_with(&format!("the key event at {at} does not check: ")),
        "{said}"
    );
    assert!(said.contains(why), "{said}");
}

#[test]
fn a_later_minted_whose_signature_is_wrong_is_named() {
    let mut f = fixture();
    let mut event = minted(f.node.device());
    // Another recovery key's digest under the same signature.
    event.recovery_key = minted(f.node.device()).recovery_key;
    let device = f.node.device_writer();

    assert_void(refused(&mut f, device, event.to_value()), "signature");
}

#[test]
fn a_later_minted_of_another_key_is_named_though_that_key_signed_it() {
    let mut f = fixture();
    let event = minted(&DeviceKey::mint(&mut OsEntropy).unwrap());
    let device = f.node.device_writer();

    assert_void(
        refused(&mut f, device, event.to_value()),
        "it names another key",
    );
}

#[test]
fn a_key_event_of_a_kind_that_has_not_shipped_is_named() {
    for kind in ["rotated", "revoked", "recovered", "minted_anew"] {
        let mut f = fixture();
        let mut content = minted(f.node.device()).to_value();
        content["kind"] = json!(kind);
        let device = f.node.device_writer();

        assert_void(
            refused(&mut f, device, content),
            "not a `minted` that follows and replaces nothing",
        );
    }
}

#[test]
fn a_copy_of_the_inception_later_in_its_device_seat_is_named() {
    let mut f = fixture();
    let device = f.node.device_writer();
    let first = f.store.log(device).unwrap().remove(0).content.unwrap();

    assert_void(
        refused(&mut f, device, first),
        "it neither begins its device seat nor follows",
    );
}

#[test]
fn a_copy_of_the_inception_right_after_it_is_void() {
    let f = fixture();
    let log = f.store.log(f.node.device_writer()).unwrap();
    let content = log[0].content.as_ref().unwrap();
    let key = f.node.device().public();

    assert_eq!(key_event(content, &[], Some(&key)), Ok(()));
    assert_eq!(
        key_event(content, &log[..1], Some(&key)),
        Err(
            "it neither begins its device seat nor follows the node identity change event that does"
                .to_owned()
        )
    );
}

#[test]
fn a_key_event_outside_a_device_seat_is_named_as_void_whatever_that_seat_is() {
    let mut f = fixture();
    let content = minted(f.node.device()).to_value();
    let ingest = f.ingest.writer;
    assert_void(
        refused(&mut f, ingest, content),
        "it stands outside a device seat",
    );

    let mut f = fixture();
    let content = minted(f.node.device()).to_value();
    let key = SeatKey::mint(&mut OsEntropy).unwrap();
    let run = f
        .node
        .certify_run_seat(&mut f.store, &key, &mut OsEntropy)
        .unwrap();
    assert_void(
        refused(&mut f, run.writer, content),
        "it stands outside a device seat",
    );
}
