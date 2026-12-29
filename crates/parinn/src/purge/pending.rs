//! What `parinn doctor` says of a pending purge (SEC-31, ADM-07): each
//! residue by its range or address, never by content, and whether the
//! audit log still lacks a transcript source the purge could not confirm.

use store::{Store, StoreError};

use super::listed;

/// Which commands finish a pending purge.
pub(super) const FINISHES: &str =
    "the next parinn purge, parinn ingest or parinn rebuild finishes it";

/// What a store's purges have still to finish.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Left {
    /// Each residue, named by its range or address.
    pub(crate) residue: Vec<String>,
    /// Whether a transcript source a purge could not confirm still waits
    /// for its audit entry.
    pub(crate) unaudited: bool,
}

/// What the purges of `store` have still to finish.
///
/// # Errors
///
/// Fails when the store's purge journal cannot be read.
pub(crate) fn left(store: &Store) -> Result<Left, StoreError> {
    let residue = store.residue()?;

    Ok(Left {
        residue: residue.iter().map(ToString::to_string).collect(),
        unaudited: store.unconfirmed()? > 0,
    })
}

impl Left {
    /// What `parinn doctor` finds wrong: nothing once every purge finished.
    pub(crate) fn findings(&self) -> Vec<String> {
        let mut findings = Vec::new();
        if !self.residue.is_empty() {
            findings.push(format!(
                "a purge is pending; {FINISHES}; not cleared: {}",
                listed(&self.residue)
            ));
        }
        if self.unaudited {
            findings.push(
                "a purge could not confirm a transcript source, which the audit log does not \
                 hold yet; the next parinn purge, parinn ingest or parinn rebuild writes it"
                    .to_owned(),
            );
        }

        findings
    }
}

#[cfg(test)]
mod tests;
