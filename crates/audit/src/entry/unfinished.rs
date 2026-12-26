//! What the audit log keeps of an append cut short, and the entry that
//! notes it (OPS-02).

use record::digest::Digest;

use super::{Counter, Kind};
use crate::log;

/// What a file of the audit log keeps of an entry whose append was cut
/// short: every byte after its last line break, which no entry holds
/// (OPS-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnfinishedEntry {
    /// The number of the file.
    pub file: u32,
    /// How many bytes it keeps, and their SHA-256.
    pub length: u64,
    pub hash: Digest,
}

impl UnfinishedEntry {
    /// The unfinished entry `bytes` at the end of file `file`; none when
    /// the file ends in a line break or is empty.
    #[must_use]
    pub fn of(file: u32, bytes: &[u8]) -> Option<Self> {
        (!bytes.is_empty()).then(|| Self {
            file,
            length: bytes.len() as u64,
            hash: Digest::of(&[bytes]),
        })
    }

    /// The name of the file that keeps it.
    #[must_use]
    pub fn file_name(&self) -> String {
        log::name(self.file)
    }
}

/// The kind, the counter, the operation and the detail of an entry that
/// notes the unfinished `entries` before it.
pub(super) fn unfinished_fields(
    entries: &[UnfinishedEntry],
) -> (&'static str, Option<&'static str>, &'static str, String) {
    let kept: Vec<String> = entries
        .iter()
        .map(|e| {
            format!(
                "{} keeps {} bytes of an unfinished entry, SHA-256 {}",
                e.file_name(),
                e.length,
                e.hash.to_hex()
            )
        })
        .collect();

    (
        Kind::Failed.as_str(),
        Some(Counter::AuditEntryUnfinished.as_str()),
        "audit log",
        kept.join("; "),
    )
}
