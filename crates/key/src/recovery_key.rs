//! The recovery key (PRV-12, PRV-17, ADR-2612061900): a composite of an
//! Ed25519 key and an ML-DSA-87 key, minted together. A key event
//! commits to it by one digest that names its hash, SHA-384, and covers
//! the algorithm set and every public key in the set's order. It signs
//! only the rotation or revocation that follows, with every key of the
//! composite; neither has shipped, so it signs nothing yet.

use std::fmt;
use std::io;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use record::digest::{RecordDigest, hex, unhex};
use serde_json::{Value, json};

use crate::KeyError;
use crate::algorithm::{SignatureAlgorithm, named, split, tag};
use crate::key_store::{Entry, KeyStore};
use crate::post_quantum::{PostQuantumKey, PostQuantumPublicKey};
use crate::random::{Entropy, draw};
use crate::signing::PublicKey;

/// The label a recovery key's digest is derived under.
const LABEL: &[u8] = b"parinn recovery key digest v1\0";

/// A recovery key's algorithm set, in its order.
const SET: [SignatureAlgorithm; 2] = [SignatureAlgorithm::Ed25519, SignatureAlgorithm::MlDsa87];

/// The stack a post-quantum key is expanded on: a debug build takes more
/// than the 1 MiB a Windows program's main thread has.
const STACK: usize = 4 * 1024 * 1024;

/// How long an expansion may take, which takes milliseconds (ENG-03).
const DEADLINE: Duration = Duration::from_secs(10);

/// The key a key event commits to by its public keys' digest, which
/// signs only the rotation or revocation that follows (PRV-12).
pub struct RecoveryKey {
    ed25519: SigningKey,
    ml_dsa_87: Box<PostQuantumKey>,
    public: RecoveryPublicKeys,
}

impl RecoveryKey {
    /// A fresh key from `entropy`, both halves.
    ///
    /// # Errors
    ///
    /// Fails when `entropy` cannot supply two seeds, or the ML-DSA-87
    /// key cannot be expanded.
    pub fn mint(entropy: &mut dyn Entropy) -> Result<Self, KeyError> {
        Self::of(draw(entropy)?, draw(entropy)?)
    }

    /// The key whose seeds `ed25519:<hex>,ml-dsa-87:<hex>` spells, as its
    /// key store entry holds them.
    ///
    /// # Errors
    ///
    /// Fails on an untagged seed, on an unknown or reserved algorithm,
    /// when a seed of the set is missing, on any other text, and when
    /// the ML-DSA-87 key cannot be expanded.
    pub fn from_seeds(text: &str) -> Result<Self, KeyError> {
        let (algorithms, seeds): (Vec<_>, Vec<_>) = text
            .split(',')
            .map(|seed| split("recovery key seed", seed))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .unzip();
        check_set(&algorithms)?;
        let seed = |at: usize| {
            unhex(seeds.get(at).copied().unwrap_or_default())
                .map_err(|e| KeyError::Malformed(format!("recovery key seed: {e}")))
        };

        Self::of(seed(0)?, seed(1)?)
    }

    /// The key of these two seeds.
    fn of(ed25519: [u8; 32], ml_dsa_87: [u8; 32]) -> Result<Self, KeyError> {
        let ed25519 = SigningKey::from_bytes(&ed25519);
        let expand = move || {
            let key = Box::new(PostQuantumKey::from_seed(ml_dsa_87));
            let public = Box::new(key.public());
            (key, public)
        };
        let (ml_dsa_87, post_quantum) = on_own_stack(DEADLINE, expand, spawn)?;
        let public = RecoveryPublicKeys {
            ed25519: PublicKey::from_bytes(ed25519.verifying_key().to_bytes()),
            ml_dsa_87: post_quantum,
        };

        Ok(Self {
            ed25519,
            ml_dsa_87,
            public,
        })
    }

    /// Its seeds in their stored form, for its key store entry alone.
    fn seeds_text(&self) -> String {
        format!(
            "{},{}",
            tag(SignatureAlgorithm::Ed25519, &hex(self.ed25519.as_bytes())),
            tag(SignatureAlgorithm::MlDsa87, &hex(self.ml_dsa_87.seed())),
        )
    }

    /// Its public keys.
    #[must_use]
    pub fn public(&self) -> &RecoveryPublicKeys {
        &self.public
    }

    /// Keeps it in `entry` of `key_store`, which must hold no key yet
    /// (SEC-10).
    ///
    /// # Errors
    ///
    /// Fails when the entry holds a key or the key store cannot be
    /// written.
    pub fn keep(&self, key_store: &dyn KeyStore, entry: &Entry) -> Result<(), KeyError> {
        key_store.put(entry, &self.seeds_text())
    }

    /// Reads it from `entry` of `key_store`.
    ///
    /// # Errors
    ///
    /// Fails when the entry holds no key or the key store cannot be
    /// read, and as [`from_seeds`](Self::from_seeds) does.
    pub fn fetch(key_store: &dyn KeyStore, entry: &Entry) -> Result<Self, KeyError> {
        Self::from_seeds(&key_store.get(entry)?)
    }
}

impl fmt::Debug for RecoveryKey {
    /// Its digest only: no log shows a private key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RecoveryKey({})", self.public.digest().0)
    }
}

/// Every public key of a recovery key, which only a rotation reveals.
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryPublicKeys {
    ed25519: PublicKey,
    ml_dsa_87: Box<PostQuantumPublicKey>,
}

impl RecoveryPublicKeys {
    /// The digest a key event commits to it by: SHA-384 over a label of
    /// its own, the algorithm set and each public key in the set's
    /// order.
    #[must_use]
    pub fn digest(&self) -> RecoveryKeyDigest {
        let set = SET.map(SignatureAlgorithm::as_str).join(",");
        RecoveryKeyDigest(RecordDigest::of(&[
            LABEL,
            set.as_bytes(),
            b"\0",
            self.ed25519.as_bytes(),
            self.ml_dsa_87.as_slice(),
        ]))
    }
}

impl fmt::Debug for RecoveryPublicKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RecoveryPublicKeys({})", self.digest().0)
    }
}

/// The digest of a recovery key, which a key event commits to. It names
/// its hash and the algorithm set it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryKeyDigest(RecordDigest);

impl RecoveryKeyDigest {
    /// The digest as a key event holds it.
    #[must_use]
    pub fn to_value(&self) -> Value {
        json!({
            "algorithm_set": SET.map(SignatureAlgorithm::as_str),
            "digest": self.0.to_string(),
        })
    }

    /// The digest a key event's JSON value holds, null when it has none.
    ///
    /// # Errors
    ///
    /// Fails on a missing digest, since a key event of an older format
    /// has none in this field, and on a bare one: neither names an
    /// algorithm set. Fails too on an algorithm set that names an
    /// unknown or reserved algorithm or lacks one of a recovery key's,
    /// on a digest of another hash, and on any other value.
    pub fn from_value(value: &Value) -> Result<Self, KeyError> {
        const WHAT: &str = "recovery key digest";
        if value.is_null() || value.is_string() {
            return Err(KeyError::NoAlgorithmSet(WHAT));
        }
        let malformed = |why: String| KeyError::Malformed(format!("{WHAT}: {why}"));
        let algorithms = value["algorithm_set"]
            .as_array()
            .ok_or_else(|| malformed("no algorithm set".to_owned()))?
            .iter()
            .map(|name| named(name.as_str().unwrap_or_default()))
            .collect::<Result<Vec<_>, _>>()?;
        check_set(&algorithms)?;

        RecordDigest::from_text(value["digest"].as_str().unwrap_or_default())
            .map(Self)
            .map_err(|e| malformed(e.to_string()))
    }
}

/// Checks that `algorithms`, read from stored data, are a recovery key's
/// algorithm set in its order.
fn check_set(algorithms: &[SignatureAlgorithm]) -> Result<(), KeyError> {
    if let Some(other) = algorithms.iter().find(|a| !SET.contains(a)) {
        return Err(KeyError::UnimplementedAlgorithm(*other));
    }
    if let Some(algorithm) = SET.into_iter().find(|a| !algorithms.contains(a)) {
        return Err(KeyError::MissingAlgorithm {
            what: "recovery key",
            algorithm,
        });
    }
    if algorithms != SET {
        return Err(KeyError::Malformed(
            "recovery key: its algorithm set is not ed25519, ml-dsa-87 in that order".to_owned(),
        ));
    }

    Ok(())
}

/// What a thread runs.
type Job = Box<dyn FnOnce() + Send>;

/// Starts `job` on a thread of its own with a stack of [`STACK`] bytes.
fn spawn(job: Job) -> io::Result<()> {
    thread::Builder::new()
        .name("parinn-key-expansion".to_owned())
        .stack_size(STACK)
        .spawn(job)
        .map(drop)
}

/// What `expand` returns, run through `spawn`, within `deadline`.
fn on_own_stack<T: Send + 'static>(
    deadline: Duration,
    expand: impl FnOnce() -> T + Send + 'static,
    spawn: impl FnOnce(Job) -> io::Result<()>,
) -> Result<T, KeyError> {
    let (done, expanded) = channel();
    let job = move || {
        // A receiver past its deadline is gone: the key is dropped here.
        let _ = done.send(expand());
    };
    spawn(Box::new(job)).map_err(KeyError::Expansion)?;

    expanded.recv_timeout(deadline).map_err(|e| {
        KeyError::Expansion(match e {
            RecvTimeoutError::Timeout => io::Error::new(
                io::ErrorKind::TimedOut,
                format!("no key within {deadline:?}"),
            ),
            RecvTimeoutError::Disconnected => io::Error::other("its thread ended without a key"),
        })
    })
}

#[cfg(test)]
mod tests;
