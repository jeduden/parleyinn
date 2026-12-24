//! Ed25519 keys of each kind, and the signatures they make. Every
//! signature names its kind (PRV-12): it signs a label, the algorithm
//! set of its key, the kind's name and the body's canonical encoding,
//! so a signature of one kind never verifies as another and none can be
//! stripped from a set (ADR-2612061900). A recovery key, which is a
//! composite, is [`recovery_key`](crate::recovery_key)'s. A result
//! receipt keeps its earlier form until the plan's last phase makes it
//! hybrid.

use std::fmt;

use ed25519_dalek::{Signer as _, SigningKey, VerifyingKey};
use record::canonical;
use record::digest::{Digest, hex, hmac_sha256, unhex};
use serde_json::Value;

use crate::algorithm::{SignatureAlgorithm, tag, untag};
use crate::key_store::{Entry, KeyStore};
use crate::random::{Entropy, draw};

/// The label every signed message starts with.
const LABEL: &[u8] = b"parinn signature v2\0";
/// The label a result receipt's signed message starts with.
const RECEIPT_LABEL: &[u8] = b"parinn signature v1\0";
/// The label a key's fingerprint is derived under.
const FINGERPRINT: &[u8] = b"parinn key fingerprint v1\0";

/// What to do with a home of an older format, none of which is migrated
/// before 1.0.0: the whole home, since a store made anew holds no device
/// seat that the kept device key certified.
const MOVE_ASIDE: &str = "move the parinn home aside and regenerate it";

/// What can go wrong with a key or a signature.
#[derive(Debug)]
pub enum KeyError {
    /// The random source failed.
    Entropy(String),
    /// A signed body has no canonical encoding.
    Encoding(canonical::Error),
    /// A signature of this kind does not verify.
    Signature(SignatureKind),
    /// A key, signature, certificate or key event is not well formed.
    Malformed(String),
    /// A stored key or signature names no algorithm.
    Untagged(&'static str),
    /// The digest of a composite key names no algorithm set, as an older
    /// format's does not.
    NoAlgorithmSet(&'static str),
    /// A stored key or signature names an algorithm the registry lacks.
    UnknownAlgorithm(String),
    /// A stored key or signature names a registered algorithm this
    /// parinn does not implement for it.
    UnimplementedAlgorithm(SignatureAlgorithm),
    /// The algorithm set of a composite key, or the one its digest names,
    /// lacks an algorithm the key signs with.
    MissingAlgorithm {
        what: &'static str,
        algorithm: SignatureAlgorithm,
    },
    /// A signature list lacks an algorithm its key's set names.
    MissingSignature {
        kind: SignatureKind,
        algorithm: SignatureAlgorithm,
    },
    /// A post-quantum key was not expanded from its seed: its thread did
    /// not start, or gave no key in time.
    Expansion(std::io::Error),
    /// A field of a certificate or key event was refused.
    Field {
        field: &'static str,
        source: Box<KeyError>,
    },
    /// A key file cannot be written or read.
    File {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    /// A key file is readable by others.
    Permissions { path: std::path::PathBuf, mode: u32 },
    /// The key store entry holds no key (SEC-10).
    Missing { entry: String },
    /// The key store entry already holds a key, which is never replaced.
    Occupied { entry: String },
    /// The key store is locked or cannot be read: not a missing key
    /// (PRV-17).
    Unavailable { entry: String, reason: String },
}

impl KeyError {
    /// Whether the key is missing from its entry, which, unlike a key
    /// store that is locked or cannot be read, may be minted anew
    /// (PRV-17, SEC-27).
    #[must_use]
    pub fn is_missing(&self) -> bool {
        matches!(self, Self::Missing { .. })
    }

    /// Whether a key or a signature was refused for the algorithm it
    /// names, or for one it lacks (ADR-2612061900).
    #[must_use]
    pub fn is_algorithm_refusal(&self) -> bool {
        match self {
            Self::Untagged(_)
            | Self::NoAlgorithmSet(_)
            | Self::UnknownAlgorithm(_)
            | Self::UnimplementedAlgorithm(_)
            | Self::MissingAlgorithm { .. }
            | Self::MissingSignature { .. } => true,
            Self::Field { source, .. } => source.is_algorithm_refusal(),
            _ => false,
        }
    }

    /// `self`, naming `field` when it is an algorithm refusal, and
    /// otherwise `otherwise`.
    pub(crate) fn in_field(
        self,
        field: &'static str,
        otherwise: impl FnOnce(Self) -> Self,
    ) -> Self {
        if self.is_algorithm_refusal() {
            Self::Field {
                field,
                source: Box::new(self),
            }
        } else {
            otherwise(self)
        }
    }

    /// Whether the key store is locked or cannot be read: a key file that
    /// cannot be read, or that others can read, included (PRV-17).
    #[must_use]
    pub fn is_unavailable(&self) -> bool {
        matches!(
            self,
            Self::Unavailable { .. } | Self::File { .. } | Self::Permissions { .. }
        )
    }
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Entropy(e) => write!(f, "draw random bytes: {e}"),
            Self::Encoding(e) => write!(f, "{e}"),
            Self::Signature(kind) => write!(f, "a {} signature does not verify", kind.as_str()),
            Self::Malformed(what) => write!(f, "malformed {what}"),
            Self::Untagged(what) => write!(
                f,
                "untagged {what}: it names no signature algorithm, as an older format does not; \
                 {MOVE_ASIDE}"
            ),
            Self::NoAlgorithmSet(what) => write!(
                f,
                "a {what} names no algorithm set, as an older format's does not; {MOVE_ASIDE}"
            ),
            Self::UnknownAlgorithm(name) => write!(f, "unknown signature algorithm {name:?}"),
            Self::UnimplementedAlgorithm(algorithm) => write!(
                f,
                "signature algorithm {} is not implemented",
                algorithm.as_str()
            ),
            Self::MissingSignature { kind, algorithm } => write!(
                f,
                "a {} signature list lacks {}",
                kind.as_str(),
                algorithm.as_str()
            ),
            Self::MissingAlgorithm { what, algorithm } => write!(
                f,
                "a {what}'s algorithm set lacks {}; if an older parinn wrote it, {MOVE_ASIDE}",
                algorithm.as_str()
            ),
            Self::Expansion(source) => write!(f, "expand a post-quantum key: {source}"),
            Self::Field { field, source } => write!(f, "{field}: {source}"),
            Self::File { path, source } => write!(f, "key file {}: {source}", path.display()),
            Self::Permissions { path, mode } => write!(
                f,
                "key file {} is readable by others (mode {mode:o}); want 600",
                path.display()
            ),
            Self::Missing { entry } => write!(f, "no key in the key store entry {entry}"),
            Self::Occupied { entry } => {
                write!(f, "the key store entry {entry} already holds a key")
            }
            Self::Unavailable { entry, reason } => {
                write!(f, "the key store entry {entry} is unavailable: {reason}")
            }
        }
    }
}

impl std::error::Error for KeyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Encoding(e) => Some(e),
            Self::Expansion(source) | Self::File { source, .. } => Some(source),
            Self::Field { source, .. } => Some(source.as_ref()),
            _ => None,
        }
    }
}

/// The kinds of signature ParleyInn makes so far; PRV-12 names confirm,
/// choose and reject besides, which land with their acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureKind {
    KeyEvent,
    SeatCertificate,
    /// A result receipt (ENG-42): its domain tag, which no principal act,
    /// post, pin or other receipt carries, so a result receipt's
    /// signature never reads as another kind's.
    ResultReceipt,
}

impl SignatureKind {
    /// The kind's name, which every signature of it signs.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KeyEvent => "key_event",
            Self::SeatCertificate => "seat_certificate",
            Self::ResultReceipt => "result_receipt",
        }
    }
}

/// An Ed25519 public key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PublicKey([u8; 32]);

impl PublicKey {
    /// The public key these bytes are; whether a point lies behind them
    /// is checked when a signature is verified.
    #[must_use]
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Its bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The algorithm it signs with.
    #[must_use]
    pub fn algorithm(&self) -> SignatureAlgorithm {
        SignatureAlgorithm::Ed25519
    }

    /// Its fingerprint: SHA-256 over a label of its own and the key in
    /// its tagged form.
    #[must_use]
    pub fn fingerprint(&self) -> Digest {
        Digest::of(&[FINGERPRINT, self.to_string().as_bytes()])
    }

    /// Its bytes as hex with no tag: the form of a result receipt and
    /// the key list, which name no algorithm until the plan's last
    /// phase.
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex(&self.0)
    }

    /// The public key `<algorithm>:<hex>` spells, as it is stored.
    ///
    /// # Errors
    ///
    /// Fails on an untagged, unknown or unimplemented algorithm, and on
    /// any other text.
    pub fn parse(text: &str) -> Result<Self, KeyError> {
        Self::from_hex(untag("public key", text)?)
    }

    /// The public key 64 lowercase hex digits spell.
    ///
    /// # Errors
    ///
    /// Fails on any other text.
    pub fn from_hex(text: &str) -> Result<Self, KeyError> {
        unhex(text)
            .map(Self)
            .map_err(|e| KeyError::Malformed(format!("public key: {e}")))
    }
}

impl fmt::Display for PublicKey {
    /// Its stored form, `<algorithm>:<hex>`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&tag(self.algorithm(), &self.to_hex()))
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PublicKey({self})")
    }
}

/// An Ed25519 signature.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Signature([u8; 64]);

impl Signature {
    /// The algorithm that made it.
    #[must_use]
    pub fn algorithm(&self) -> SignatureAlgorithm {
        SignatureAlgorithm::Ed25519
    }

    /// Its bytes as hex with no tag: a result receipt's form.
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex(&self.0)
    }

    /// The signature `<algorithm>:<hex>` spells, as it is stored.
    ///
    /// # Errors
    ///
    /// Fails on an untagged, unknown or unimplemented algorithm, and on
    /// any other text.
    pub fn parse(text: &str) -> Result<Self, KeyError> {
        Self::from_hex(untag("signature", text)?)
    }

    /// The signature 128 lowercase hex digits spell.
    ///
    /// # Errors
    ///
    /// Fails on any other text.
    pub fn from_hex(text: &str) -> Result<Self, KeyError> {
        let malformed = |e: String| KeyError::Malformed(format!("signature: {e}"));
        if text.len() != 128 || !text.is_char_boundary(64) {
            return Err(malformed(format!(
                "want 128 hex digits, got {}",
                text.len()
            )));
        }
        let (a, b) = text.split_at(64);
        let (a, b): ([u8; 32], [u8; 32]) = (
            unhex(a).map_err(|e| malformed(e.to_string()))?,
            unhex(b).map_err(|e| malformed(e.to_string()))?,
        );
        let mut out = [0; 64];
        out[..32].copy_from_slice(&a);
        out[32..].copy_from_slice(&b);

        Ok(Self(out))
    }
}

impl fmt::Display for Signature {
    /// Its stored form, `<algorithm>:<hex>`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&tag(self.algorithm(), &self.to_hex()))
    }
}

impl fmt::Debug for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Signature({self})")
    }
}

/// The message a signature of `kind` over `body` signs, by a key whose
/// algorithm set is `set`.
fn message(
    set: &[SignatureAlgorithm],
    kind: SignatureKind,
    body: &Value,
) -> Result<Vec<u8>, KeyError> {
    let canonical = canonical::encode(body).map_err(KeyError::Encoding)?;
    let mut out = if kind == SignatureKind::ResultReceipt {
        RECEIPT_LABEL.to_vec()
    } else {
        let names: Vec<&str> = set.iter().map(|a| a.as_str()).collect();
        let mut out = LABEL.to_vec();
        out.extend_from_slice(names.join(",").as_bytes());
        out.push(0);
        out
    };
    out.extend_from_slice(kind.as_str().as_bytes());
    out.push(0);
    out.extend_from_slice(canonical.as_bytes());

    Ok(out)
}

/// Checks that `signatures` is `public`'s signature list of `kind` over
/// `body`: one signature for each algorithm of the key's set, which is
/// read from the key, never from a signature.
///
/// # Errors
///
/// Fails when the list lacks an algorithm of the set or holds more, when
/// a signature does not verify, or when `body` has no canonical
/// encoding.
pub fn verify(
    public: &PublicKey,
    kind: SignatureKind,
    body: &Value,
    signatures: &[Signature],
) -> Result<(), KeyError> {
    let algorithm = public.algorithm();
    let message = message(&[algorithm], kind, body)?;
    let signature = match signatures {
        [signature] if signature.algorithm() == algorithm => signature,
        _ if signatures.iter().all(|s| s.algorithm() != algorithm) => {
            return Err(KeyError::MissingSignature { kind, algorithm });
        }
        _ => {
            return Err(KeyError::Malformed(
                "signature list: more signatures than its key's set names".to_owned(),
            ));
        }
    };
    let key = VerifyingKey::from_bytes(&public.0).map_err(|_| KeyError::Signature(kind))?;
    key.verify_strict(
        &message,
        &ed25519_dalek::Signature::from_bytes(&signature.0),
    )
    .map_err(|_| KeyError::Signature(kind))
}

macro_rules! signing_key {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        pub struct $name(SigningKey);

        impl $name {
            /// A fresh key from `entropy`.
            ///
            /// # Errors
            ///
            /// Fails when `entropy` cannot supply 32 bytes.
            pub fn mint(entropy: &mut dyn Entropy) -> Result<Self, KeyError> {
                Ok(Self(SigningKey::from_bytes(&draw(entropy)?)))
            }

            /// The key whose seed `<algorithm>:<hex>` spells, as its key
            /// store entry holds it.
            ///
            /// # Errors
            ///
            /// Fails on an untagged, unknown or unimplemented
            /// algorithm, and on any other text.
            pub fn from_seed(text: &str) -> Result<Self, KeyError> {
                unhex(untag("key seed", text)?)
                    .map(|seed| Self(SigningKey::from_bytes(&seed)))
                    .map_err(|e| KeyError::Malformed(format!("key seed: {e}")))
            }

            /// Its seed in its stored form, for its key file alone.
            pub(crate) fn seed_text(&self) -> String {
                tag(SignatureAlgorithm::Ed25519, &hex(&self.0.to_bytes()))
            }

            /// A secret only this key's holder knows, named by `label`:
            /// the same for the same key and label and unrelated to any
            /// other label's, so a node's local names derive from its key
            /// set and rebuild with it (I10).
            #[must_use]
            pub fn derive_secret(&self, label: &[u8]) -> [u8; 32] {
                let seed = self.0.to_bytes();
                *hmac_sha256(&seed, &[b"parinn derived secret v1\0", label]).as_bytes()
            }

            /// Its public half.
            #[must_use]
            pub fn public(&self) -> PublicKey {
                PublicKey(self.0.verifying_key().to_bytes())
            }

            /// Its signature of `kind` over `body`.
            ///
            /// # Errors
            ///
            /// Fails when `body` has no canonical encoding.
            pub fn sign(&self, kind: SignatureKind, body: &Value) -> Result<Signature, KeyError> {
                let set = [self.public().algorithm()];
                Ok(Signature(self.0.sign(&message(&set, kind, body)?).to_bytes()))
            }

            /// Keeps it in `entry` of `store`, which must hold no key
            /// yet (SEC-10).
            ///
            /// # Errors
            ///
            /// Fails when the entry holds a key or the key store cannot
            /// be written.
            pub fn keep(&self, store: &dyn KeyStore, entry: &Entry) -> Result<(), KeyError> {
                store.put(entry, &self.seed_text())
            }

            /// Reads it from `entry` of `store`.
            ///
            /// # Errors
            ///
            /// Fails when the entry holds no key, the key store cannot
            /// be read, or the entry holds no seed.
            pub fn fetch(store: &dyn KeyStore, entry: &Entry) -> Result<Self, KeyError> {
                Self::from_seed(&store.get(entry)?)
            }
        }

        impl fmt::Debug for $name {
            /// Its public half only: no log shows a private key.
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.public())
            }
        }
    };
}

signing_key!(
    /// A node's device key: it certifies the node's seat keys and signs
    /// its key events.
    DeviceKey
);
signing_key!(
    /// A seat's key: it countersigns its seat certificate, and later
    /// signs the seat's room acts and seals its writer.
    SeatKey
);

#[cfg(test)]
mod tests;
