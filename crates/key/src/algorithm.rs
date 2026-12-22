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
    /// Registered, and linked by a later phase of the plan.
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

/// The hex of `text`, a `what`, tagged with an implemented algorithm,
/// which is Ed25519 alone so far.
pub(crate) fn untag<'a>(what: &'static str, text: &'a str) -> Result<&'a str, KeyError> {
    let (name, hex) = text.split_once(':').ok_or(KeyError::Untagged(what))?;
    match SignatureAlgorithm::parse(name) {
        Some(SignatureAlgorithm::Ed25519) => Ok(hex),
        Some(other) => Err(KeyError::UnimplementedAlgorithm(other)),
        None => Err(KeyError::UnknownAlgorithm(
            name.chars().take(SHOWN_TAG).collect(),
        )),
    }
}

#[cfg(test)]
mod tests;
