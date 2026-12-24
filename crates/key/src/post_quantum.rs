//! Post-quantum keys: ML-DSA-87 (FIPS 204) through `ml-dsa`
//! (ADR-2612081000), the half a hybrid key holds beside its Ed25519
//! one. A key is its 32-byte seed. Signing is deterministic, so it
//! draws no randomness and the same message gets the same signature.
//! Which bytes a signature covers, and its kind (PRV-12), are the
//! hybrid formats' to say. A recovery key holds one
//! ([`recovery_key`](crate::recovery_key)).

use ml_dsa::signature::{Keypair as _, Signer as _};
use ml_dsa::{EncodedSignature, EncodedVerifyingKey, MlDsa87, Signature, SigningKey, VerifyingKey};

use crate::KeyError;
use crate::random::{Entropy, draw};

/// An encoded ML-DSA-87 public key.
pub type PostQuantumPublicKey = [u8; 2592];

/// An encoded ML-DSA-87 signature.
pub type PostQuantumSignature = [u8; 4627];

/// A post-quantum secret key, wiped when dropped.
pub struct PostQuantumKey(SigningKey<MlDsa87>);

impl PostQuantumKey {
    /// A fresh key from a seed `entropy` supplies.
    ///
    /// # Errors
    ///
    /// Fails when `entropy` cannot supply 32 bytes.
    pub fn mint(entropy: &mut dyn Entropy) -> Result<Self, KeyError> {
        Ok(Self::from_seed(draw(entropy)?))
    }

    /// The key of `seed`.
    #[must_use]
    pub fn from_seed(seed: [u8; 32]) -> Self {
        Self(SigningKey::from_seed(&seed.into()))
    }

    /// Its seed, for its key store entry alone.
    pub(crate) fn seed(&self) -> &[u8] {
        self.0.as_seed()
    }

    /// Its public half.
    #[must_use]
    pub fn public(&self) -> PostQuantumPublicKey {
        self.0.verifying_key().encode().into()
    }

    /// Its signature of `message`, with an empty FIPS 204 context.
    ///
    /// # Errors
    ///
    /// Fails when no signature can be made, which FIPS 204's rejection
    /// sampling leaves possible and never likely.
    pub fn sign(&self, message: &[u8]) -> Result<PostQuantumSignature, KeyError> {
        let signature = self.0.try_sign(message);
        signature
            .map(|s| s.encode().into())
            .map_err(|_| KeyError::Malformed("post-quantum signature".into()))
    }
}

/// Whether `signature` is `public`'s signature of `message`, with an
/// empty FIPS 204 context.
#[must_use]
pub fn verifies(
    public: &PostQuantumPublicKey,
    message: &[u8],
    signature: &PostQuantumSignature,
) -> bool {
    verifies_in(public, &[], message, signature)
}

/// [`verifies`] under `context`; bytes that decode to no signature
/// verify nothing.
fn verifies_in(
    public: &PostQuantumPublicKey,
    context: &[u8],
    message: &[u8],
    signature: &PostQuantumSignature,
) -> bool {
    let public = VerifyingKey::<MlDsa87>::decode(&EncodedVerifyingKey::<MlDsa87>::from(*public));

    Signature::<MlDsa87>::decode(&EncodedSignature::<MlDsa87>::from(*signature))
        .is_some_and(|s| public.verify_with_context(message, context, &s))
}

#[cfg(test)]
mod tests;
