use std::error::Error as _;
use std::mem::MaybeUninit;

use super::*;
use crate::key_store::FileKeyStore;
use crate::random::Counted;
use testkit::TempDir;

/// A key of the seeds `[1; 32]` and `[2; 32]`.
fn minted() -> RecoveryKey {
    RecoveryKey::mint(&mut Counted::default()).unwrap()
}

/// The stored form of the seeds `[1; 32]` and `[2; 32]`.
fn seeds() -> String {
    format!("ed25519:{},ml-dsa-87:{}", "01".repeat(32), "02".repeat(32))
}

#[test]
fn a_recovery_key_mints_an_ed25519_and_an_ml_dsa_87_key_from_two_seeds() {
    let key = minted();

    let ed25519 = SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes();
    let ml_dsa_87 = PostQuantumKey::from_seed([2; 32]).public();
    assert_eq!(key.public().ed25519.as_bytes(), &ed25519);
    assert_eq!(*key.public().ml_dsa_87, ml_dsa_87);
    assert_eq!(key.seeds_text(), seeds());
}

#[test]
fn a_random_source_that_fails_for_either_seed_mints_no_key() {
    /// Supplies the fills left, then none.
    struct Left(u8);
    impl Entropy for Left {
        fn fill<'b>(&mut self, buf: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], KeyError> {
            self.0 = self
                .0
                .checked_sub(1)
                .ok_or_else(|| KeyError::Entropy("dry".into()))?;
            Ok(buf.write_copy_of_slice(&vec![self.0; buf.len()]))
        }
    }

    for left in [0, 1] {
        assert!(matches!(
            RecoveryKey::mint(&mut Left(left)),
            Err(KeyError::Entropy(_))
        ));
    }
    assert!(RecoveryKey::mint(&mut Left(2)).is_ok());
}

#[test]
fn the_digest_is_sha_384_over_the_label_the_set_and_both_public_keys_in_order() {
    let mut covered = b"parinn recovery key digest v1\0ed25519,ml-dsa-87\0".to_vec();
    covered.extend(SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes());
    covered.extend(PostQuantumKey::from_seed([2; 32]).public());

    let value = minted().public().digest().to_value();

    assert_eq!(
        value,
        json!({
            "algorithm_set": ["ed25519", "ml-dsa-87"],
            "digest": RecordDigest::of(&[&covered]).to_string(),
        })
    );
    // The same bytes hashed by another implementation, Python's hashlib.
    assert_eq!(
        value["digest"],
        "sha384:f940abd5d2ea2c2896fa495affc0117b72d27eeb337b101ab4c062bfbe2f7878e4629946d5bd0745d8bba648d7096786"
    );
}

#[test]
fn a_change_to_either_public_key_changes_the_digest() {
    let public = minted().public().clone();
    let mut ed25519 = public.clone();
    ed25519.ed25519 = PublicKey::from_bytes([7; 32]);
    let mut ml_dsa_87 = public.clone();
    ml_dsa_87.ml_dsa_87[2591] ^= 1;

    assert_ne!(ed25519.digest(), public.digest());
    assert_ne!(ml_dsa_87.digest(), public.digest());
}

#[test]
fn a_recovery_key_is_kept_and_fetched_with_both_seeds() {
    let dir = TempDir::new().unwrap();
    let store = FileKeyStore::new(dir.path().join("keys"));
    let key = minted();

    key.keep(&store, &Entry::recovery()).unwrap();

    assert_eq!(store.get(&Entry::recovery()).unwrap(), seeds());
    let again = RecoveryKey::fetch(&store, &Entry::recovery()).unwrap();
    assert_eq!(again.public(), key.public());
    assert!(matches!(
        RecoveryKey::fetch(&store, &Entry::device()),
        Err(KeyError::Missing { .. })
    ));
}

#[test]
fn an_entry_that_lacks_a_seed_or_names_another_algorithm_is_an_algorithm_refusal() {
    let (one, two) = ("01".repeat(32), "02".repeat(32));
    for (text, said) in [
        (
            format!("ed25519:{one}"),
            "a recovery key's algorithm set lacks ml-dsa-87; if an older parinn wrote it, move the \
             parinn home aside and regenerate it",
        ),
        (
            format!("ml-dsa-87:{two}"),
            "a recovery key's algorithm set lacks ed25519; if an older parinn wrote it, move the \
             parinn home aside and regenerate it",
        ),
        (
            one.clone(),
            "untagged recovery key seed: it names no signature algorithm, as an older format does \
             not; move the parinn home aside and regenerate it",
        ),
        (
            format!("ed25519:{one},rsa:{two}"),
            "unknown signature algorithm \"rsa\"",
        ),
        (
            format!("ed25519:{one},slh-dsa-128s:{two}"),
            "signature algorithm slh-dsa-128s is not implemented",
        ),
    ] {
        let err = RecoveryKey::from_seeds(&text).unwrap_err();

        assert!(err.is_algorithm_refusal(), "{err}");
        assert_eq!(err.to_string(), said);
    }
}

#[test]
fn an_entry_whose_seeds_do_not_read_is_malformed_and_shows_no_seed() {
    let (one, two) = ("01".repeat(32), "02".repeat(32));
    for text in [
        format!("ml-dsa-87:{two},ed25519:{one}"),
        format!("ed25519:{one},ml-dsa-87:{two},ml-dsa-87:{two}"),
        format!("ed25519:{one},ml-dsa-87:0202"),
        format!("ed25519:zz,ml-dsa-87:{two}"),
    ] {
        let err = RecoveryKey::from_seeds(&text).unwrap_err();

        assert!(matches!(err, KeyError::Malformed(_)), "{err}");
        assert!(!err.to_string().contains("0202"), "{err}");
        assert!(!err.to_string().contains("0101"), "{err}");
    }
}

#[test]
fn an_algorithm_set_out_of_order_is_malformed_and_says_the_order() {
    let (one, two) = ("01".repeat(32), "02".repeat(32));

    let err = RecoveryKey::from_seeds(&format!("ml-dsa-87:{two},ed25519:{one}")).unwrap_err();

    assert_eq!(
        err.to_string(),
        "malformed recovery key: its algorithm set is not ed25519, ml-dsa-87 in that order"
    );
}

#[test]
fn a_recovery_key_shows_only_its_digest() {
    let key = minted();
    let digest = key.public().digest().0;

    assert_eq!(format!("{key:?}"), format!("RecoveryKey({digest})"));
    assert_eq!(
        format!("{:?}", key.public()),
        format!("RecoveryPublicKeys({digest})")
    );
}

#[test]
fn a_digest_round_trips_through_its_value() {
    let digest = minted().public().digest();

    assert_eq!(
        RecoveryKeyDigest::from_value(&digest.to_value()).unwrap(),
        digest
    );
}

#[test]
fn a_digest_of_an_older_format_or_another_algorithm_set_is_an_algorithm_refusal() {
    let sha_384 = format!("sha384:{}", "a".repeat(96));
    let no_set = "a recovery key digest names no algorithm set, as an older format's does not; move \
                the parinn home aside and regenerate it";
    for (value, said) in [
        // A key event of an older format has no such field at all.
        (json!(null), no_set),
        (json!("a".repeat(64)), no_set),
        (json!(sha_384), no_set),
        (
            json!({"algorithm_set": ["ed25519"], "digest": sha_384}),
            "a recovery key's algorithm set lacks ml-dsa-87; if an older parinn wrote it, move the \
             parinn home aside and regenerate it",
        ),
        (
            json!({"algorithm_set": [], "digest": sha_384}),
            "a recovery key's algorithm set lacks ed25519; if an older parinn wrote it, move the \
             parinn home aside and regenerate it",
        ),
        (
            json!({"algorithm_set": ["ed25519", "rsa"], "digest": sha_384}),
            "unknown signature algorithm \"rsa\"",
        ),
        (
            json!({"algorithm_set": ["ed25519", "slh-dsa-128s"], "digest": sha_384}),
            "signature algorithm slh-dsa-128s is not implemented",
        ),
    ] {
        let err = RecoveryKeyDigest::from_value(&value).unwrap_err();

        assert!(err.is_algorithm_refusal(), "{value}: {err}");
        assert_eq!(err.to_string(), said, "{value}");
    }
}

#[test]
fn a_digest_of_another_hash_or_shape_is_malformed() {
    let set = json!(["ed25519", "ml-dsa-87"]);
    let sha_384 = format!("sha384:{}", "a".repeat(96));
    for value in [
        json!({"digest": sha_384}),
        json!({"algorithm_set": ["ml-dsa-87", "ed25519"], "digest": sha_384}),
        json!({"algorithm_set": set}),
        json!({"algorithm_set": set, "digest": "a".repeat(96)}),
        json!({"algorithm_set": set, "digest": format!("sha256:{}", "a".repeat(64))}),
    ] {
        let err = RecoveryKeyDigest::from_value(&value).unwrap_err();

        assert!(matches!(err, KeyError::Malformed(_)), "{value}: {err}");
    }
}

/// The I/O error an expansion that failed kept.
fn kept(failed: Result<u8, KeyError>) -> io::Error {
    match failed {
        Err(KeyError::Expansion(source)) => source,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_expansion_whose_thread_does_not_start_keeps_the_cause() {
    let refused = |_: Job| Err(io::Error::from(io::ErrorKind::WouldBlock));

    let source = kept(on_own_stack(DEADLINE, || 1, refused));

    assert_eq!(source.kind(), io::ErrorKind::WouldBlock);
    let err = KeyError::Expansion(source);
    assert!(err.source().is_some());
    assert!(!err.is_algorithm_refusal());
    assert!(
        err.to_string().starts_with("expand a post-quantum key: "),
        "{err}"
    );
}

#[test]
fn an_expansion_past_its_deadline_times_out() {
    let mut held = None;
    let hold = |job: Job| {
        held = Some(job);
        Ok(())
    };

    let source = kept(on_own_stack(Duration::from_millis(1), || 1, hold));

    assert_eq!(source.kind(), io::ErrorKind::TimedOut);
    assert_eq!(source.to_string(), "no key within 1ms");
    // The late thread finds no one waiting and ends quietly.
    held.unwrap()();
}

#[test]
fn an_expansion_whose_thread_ends_without_a_key_fails() {
    let dropped = |job: Job| {
        drop(job);
        Ok(())
    };

    let source = kept(on_own_stack(DEADLINE, || 1, dropped));

    assert_eq!(source.to_string(), "its thread ended without a key");
}

#[test]
fn a_key_is_expanded_from_a_thread_with_a_small_stack() {
    let (done, minted) = channel();
    thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || done.send(RecoveryKey::mint(&mut Counted::default()).map(drop)))
        .unwrap();

    assert!(minted.recv_timeout(DEADLINE).unwrap().is_ok());
}
