//! What `parinn doctor` says of a pending purge (SEC-31, ADM-07): each
//! residue by its range or address, never by content, and whether the
//! audit log still lacks an entry for a transcript source whose
//! consumed-prefix hash the purge could not recompute.

use store::{Store, StoreError};

use super::listed;

/// Which commands finish a pending purge.
pub(crate) const FINISHES: &str =
    "the next parinn purge, parinn ingest or parinn rebuild finishes it";

/// What a store's purges have still to finish.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Left {
    /// Each residue, named by its range or address.
    pub(crate) residue: Vec<String>,
    /// Whether the audit log lacks an entry for a transcript source whose
    /// consumed-prefix hash a purge could not recompute.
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
                "a purge could not recompute a transcript source's consumed-prefix hash, and the \
                 audit log has no entry for it yet; the next parinn purge, parinn ingest or parinn rebuild writes it"
                    .to_owned(),
            );
        }

        findings
    }
}

#[cfg(test)]
mod tests;
