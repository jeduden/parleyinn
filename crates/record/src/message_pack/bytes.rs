//! A byte field as MessagePack `bin`, for
//! `#[serde(with = "record::message_pack::bytes")]`. Without it serde
//! writes a byte vector as an array of integers. Reading takes `bin`
//! alone: text and arrays are refused.

use std::fmt;
use std::marker::PhantomData;

use serde::de::{self, Deserializer, Visitor};
use serde::ser::Serializer;

/// Writes `value` as `bin`.
///
/// # Errors
///
/// Fails as the serializer does.
pub fn serialize<T, S>(value: &T, serializer: S) -> Result<S::Ok, S::Error>
where
    T: AsRef<[u8]>,
    S: Serializer,
{
    serializer.serialize_bytes(value.as_ref())
}

/// Reads `bin` into a byte vector or array.
///
/// # Errors
///
/// Fails on any other kind of value, and on a length the array does not
/// have.
pub fn deserialize<'de, T, D>(deserializer: D) -> Result<T, D::Error>
where
    T: TryFrom<Vec<u8>>,
    D: Deserializer<'de>,
{
    deserializer.deserialize_byte_buf(Bytes(PhantomData))
}

struct Bytes<T>(PhantomData<T>);

impl<T: TryFrom<Vec<u8>>> Visitor<'_> for Bytes<T> {
    type Value = T;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("bytes of the field's length")
    }

    fn visit_bytes<E: de::Error>(self, bytes: &[u8]) -> Result<T, E> {
        let len = bytes.len();

        T::try_from(bytes.to_vec()).map_err(|_| E::invalid_length(len, &self))
    }
}
