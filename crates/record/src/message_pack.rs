//! Strict MessagePack, one spelling for each value (ADR-2612220800):
//! the record's canonical encoding once its stored formats move to it.
//! Nothing reads or writes a stored format through it yet.
//!
//! Values go through serde and rmp-serde. A typed struct is a
//! positional array, a byte field is `bin` through [`bytes`], integers
//! and headers take their shortest form, and a free-form object is a
//! map with its keys in byte order, as `serde_json` holds it with
//! `preserve_order` off. A hashed type holds no `HashMap`, and no
//! `u128` or `i128`, which rmp-serde writes as bytes.
//!
//! [`decode`] reads hostile input. It walks the bytes first, then
//! decodes, encodes the value again and accepts only identical bytes.

use std::fmt;
use std::str::Utf8Error;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::canonical::MAX_SAFE;

pub mod bytes;
mod walk;

/// The most bytes one encoded value takes.
pub const MAX_BYTES: usize = 64 << 20;

/// The most arrays and maps one value nests: room for a harness line
/// nested as deep as `serde_json` reads one (128), inside the record's
/// own fields.
pub const MAX_DEPTH: usize = 192;

/// Why a value has no encoding, or bytes are not one.
#[derive(Debug)]
pub enum Error {
    /// The encoding's length in bytes, past [`MAX_BYTES`].
    TooLarge(usize),
    /// Arrays and maps nested past [`MAX_DEPTH`].
    TooDeep,
    /// The input ends inside a value.
    Truncated,
    /// Bytes follow the value.
    Trailing,
    /// The marker MessagePack never writes, `0xc1`.
    Reserved,
    /// A floating-point number.
    Float,
    /// An extension type.
    Extension,
    /// An integer past ±(2^53 - 1).
    Integer(i128),
    /// A map key that is not text.
    NonTextKey,
    /// A map that holds a key twice.
    DuplicateKey,
    /// A map whose keys are not in byte order.
    UnsortedKeys,
    /// Text that is not UTF-8.
    Utf8(Utf8Error),
    /// serde cannot write the value.
    Encode(rmp_serde::encode::Error),
    /// The value does not fit the type read: a field too many or too
    /// few, or a value of another kind, such as text for bytes.
    Decode(rmp_serde::decode::Error),
    /// A second spelling: the value read encodes to other bytes.
    NotCanonical,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("message pack: ")?;
        match self {
            Self::TooLarge(n) => write!(f, "{n} bytes is past the limit of {MAX_BYTES}"),
            Self::TooDeep => write!(f, "nested past the depth limit of {MAX_DEPTH}"),
            Self::Truncated => f.write_str("the input ends inside a value"),
            Self::Trailing => f.write_str("bytes follow the value"),
            Self::Reserved => f.write_str("the reserved marker 0xc1"),
            Self::Float => f.write_str("a floating-point number"),
            Self::Extension => f.write_str("an extension type"),
            Self::Integer(n) => write!(f, "{n} is not within ±(2^53 - 1)"),
            Self::NonTextKey => f.write_str("a map key is not text"),
            Self::DuplicateKey => f.write_str("a map key is repeated"),
            Self::UnsortedKeys => f.write_str("map keys are not in byte order"),
            Self::Utf8(e) => write!(f, "text is not utf-8: {e}"),
            Self::Encode(e) => write!(f, "cannot encode the value: {e}"),
            Self::Decode(e) => write!(f, "the value does not fit its type: {e}"),
            Self::NotCanonical => f.write_str("not the canonical encoding of its value"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Utf8(e) => Some(e),
            Self::Encode(e) => Some(e),
            Self::Decode(e) => Some(e),
            _ => None,
        }
    }
}

/// `value`'s encoding.
///
/// # Errors
///
/// Fails on a value serde cannot write, or whose encoding [`decode`]
/// would refuse: past a limit, or holding a float, an integer past
/// ±(2^53 - 1) or a map whose keys are not text in byte order.
pub fn encode<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, Error> {
    let bytes = rmp_serde::to_vec(value).map_err(Error::Encode)?;
    walk::check(&bytes)?;

    Ok(bytes)
}

/// The value `bytes` are the encoding of.
///
/// # Errors
///
/// Fails on any bytes [`encode`] would not write for a `T`.
pub fn decode<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    walk::check(bytes)?;
    let value: T = rmp_serde::from_slice(bytes).map_err(Error::Decode)?;
    if encode(&value)? != bytes {
        return Err(Error::NotCanonical);
    }

    Ok(value)
}

#[cfg(test)]
mod tests;
