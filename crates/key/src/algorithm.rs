//! The closed registry of signature algorithms (ADR-2612061900). Every
//! stored public key, signature and key seed names its own, as
//! `<algorithm>:<hex>`, so none can be read as another's and a level
//! change is a rotation, not a format change.

use crate::KeyError;

/// The most characters of an unknown tag an error carries: the tag is
/// stored data.
const SHOWN_TAG: usize = 32;

/// A signature algorithm of the registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureAlgorithm {
    Ed25519,
    /// A recovery key's second half; no other key signs with it yet.
    MlDsa87,
    /// Reserved: nothing implements it.
    SlhDsa128s,
}

impl SignatureAlgorithm {
    /// The tag that names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ed25519 => "ed25519",
            Self::MlDsa87 => "ml-dsa-87",
            Self::SlhDsa128s => "slh-dsa-128s",
        }
    }

    /// The algorithm `name` names.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Ed25519, Self::MlDsa87, Self::SlhDsa128s]
            .into_iter()
            .find(|a| a.as_str() == name)
    }
}

/// `hex` tagged with `algorithm`.
pub(crate) fn tag(algorithm: SignatureAlgorithm, hex: &str) -> String {
    format!("{}:{hex}", algorithm.as_str())
}

/// The registered algorithm `name`, read from stored data, names.
pub(crate) fn named(name: &str) -> Result<SignatureAlgorithm, KeyError> {
    SignatureAlgorithm::parse(name)
        .ok_or_else(|| KeyError::UnknownAlgorithm(name.chars().take(SHOWN_TAG).collect()))
}

/// The registered algorithm `text`, a `what`, is tagged with, and its hex.
pub(crate) fn split<'a>(
    what: &'static str,
    text: &'a str,
) -> Result<(SignatureAlgorithm, &'a str), KeyError> {
    let (name, hex) = text.split_once(':').ok_or(KeyError::Untagged(what))?;

    Ok((named(name)?, hex))
}

/// The hex of `text`, a `what`, tagged with Ed25519: the one algorithm
/// a key that is no composite has so far.
pub(crate) fn untag<'a>(what: &'static str, text: &'a str) -> Result<&'a str, KeyError> {
    match split(what, text)? {
        (SignatureAlgorithm::Ed25519, hex) => Ok(hex),
        (other, _) => Err(KeyError::UnimplementedAlgorithm(other)),
    }
}

#[cfg(test)]
mod tests;
