//! Where random bits come from: the OS's random source through
//! `getrandom`, behind a trait a test replaces with a counter.
//!
//! A draw starts from memory that holds no value yet, and only the bytes
//! the source hands back as filled become the draw. A buffer of zeros in
//! their place would be a value to fall back to: a source that reported
//! success without filling it would give every key, nonce and commitment
//! key the same known bytes, and nothing would fail.

use std::mem::MaybeUninit;

use crate::KeyError;

/// A source of random bytes.
pub trait Entropy {
    /// Fills all of `buf` with random bytes and returns the bytes it
    /// filled. Until then `buf` holds no value, so there is none to fall
    /// back to.
    ///
    /// # Errors
    ///
    /// Fails when the source cannot supply them.
    fn fill<'b>(&mut self, buf: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], KeyError>;
}

/// The OS's random source.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsEntropy;

impl Entropy for OsEntropy {
    fn fill<'b>(&mut self, buf: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], KeyError> {
        getrandom::fill_uninit(buf).map_err(|e| KeyError::Entropy(e.to_string()))
    }
}

/// `N` fresh random bytes from `entropy`.
///
/// # Errors
///
/// Fails when `entropy` cannot supply them, or fills fewer than `N`.
pub fn draw<const N: usize>(entropy: &mut dyn Entropy) -> Result<[u8; N], KeyError> {
    let mut buf = [MaybeUninit::uninit(); N];
    let bytes: &[u8] = entropy.fill(&mut buf)?;

    bytes.try_into().map_err(|_| {
        let filled = bytes.len();
        KeyError::Entropy(format!("the source filled {filled} of the {N} bytes asked"))
    })
}

/// A deterministic stand-in for a test: each fill writes its own count,
/// 1, 2, 3 and on, into every byte.
#[cfg(test)]
#[derive(Debug, Default)]
pub struct Counted(u8);

#[cfg(test)]
impl Entropy for Counted {
    fn fill<'b>(&mut self, buf: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], KeyError> {
        self.0 = self.0.wrapping_add(1);
        Ok(buf.write_copy_of_slice(&vec![self.0; buf.len()]))
    }
}

#[cfg(test)]
mod tests;
