//! Index bytes made in memory, as git writes them.

use crate::index::{Entry, REGULAR, Stat};
use crate::sha1::Sha1;

/// The bytes of one entry of an index of `version`, `extended` the
/// extended flags (version 3) and `stage` its merge stage.
pub(crate) fn entry_bytes(entry: &Entry, extended: Option<u16>, stage: u16) -> Vec<u8> {
    let s = &entry.stat;
    let mut out = Vec::new();
    for word in [
        s.ctime.0, s.ctime.1, s.mtime.0, s.mtime.1, s.dev, s.ino, entry.mode, s.uid, s.gid, s.size,
    ] {
        out.extend(word.to_be_bytes());
    }
    out.extend(entry.id);
    let len = u16::try_from(entry.path.len().min(0xfff)).unwrap();
    let flags = len | (stage << 12) | if extended.is_some() { 0x4000 } else { 0 };
    out.extend(flags.to_be_bytes());
    if let Some(extra) = extended {
        out.extend(extra.to_be_bytes());
    }
    out.extend(&entry.path);
    let padded = (out.len() + 8) & !7;
    out.resize(padded, 0);
    out
}

/// An index of `version` from the bytes of its entries and extensions,
/// with its checksum.
pub(crate) fn index_of(version: u32, count: u32, body: &[u8]) -> Vec<u8> {
    let mut out = b"DIRC".to_vec();
    out.extend(version.to_be_bytes());
    out.extend(count.to_be_bytes());
    out.extend(body);
    let mut sha = Sha1::new();
    sha.update(&out);
    out.extend(sha.finish());
    out
}

/// A version 2 index of `entries`.
pub(crate) fn index(entries: &[Entry]) -> Vec<u8> {
    let body: Vec<u8> = entries
        .iter()
        .flat_map(|e| entry_bytes(e, None, 0))
        .collect();
    index_of(2, u32::try_from(entries.len()).unwrap(), &body)
}

/// A regular file's entry for `path` staged as `id`.
pub(crate) fn file(path: &str, id: [u8; 20]) -> Entry {
    Entry {
        path: path.as_bytes().to_vec(),
        mode: REGULAR,
        id,
        stat: Stat::default(),
    }
}
