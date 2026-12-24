//! A backup restore (ADM-06): what of a copy this node reinstates as
//! received events, what it refuses, and what it records.

mod refusal;

use store::Store;

pub use refusal::Refusal;

use crate::origin;
use crate::verify::{Report, VerifyError, verify};

/// Checks `copy`, a backup's store, before anything else of it is read
/// (ADM-06): that it holds no schema object this parinn does not ship,
/// then its whole record against the device key of the node it was taken
/// of. That node is one whose device seat holds its device key's
/// inception; a copy holds a device seat of another node too once its
/// node reinstated a backup itself, so each one's key is tried, and the
/// copy passes with the first that verifies it.
///
/// # Errors
///
/// Fails with the first failure under the first key, or as a missing
/// genesis when no device seat holds an inception.
pub fn verify_copy(copy: &Store) -> Result<Report, VerifyError> {
    let objects = copy.foreign_schema_objects()?;
    if !objects.is_empty() {
        return Err(VerifyError::Unshipped { objects });
    }
    let mut first = None;
    for key in origin::device_keys(copy)? {
        match verify(copy, &key) {
            Ok(report) => return Ok(report),
            Err(e) => first = first.or(Some(e)),
        }
    }

    Err(first.unwrap_or(VerifyError::Genesis(
        "no device seat of the copy holds the inception of the device key that certified it",
    )))
}

#[cfg(test)]
mod tests;
