//! Where an ingest goes on reading its transcript source: past its
//! position while the prefix it consumed stands (REC-03), else in a new
//! transcript generation (REC-07).

use std::path::Path;

use record::digest::Digest;
use record::event::EventKind;
use record::id::Address;
use redaction::Redactor;
use store::source::prefix_digest;
use store::{Placed, Position, Source, Store};

use super::Named;
use crate::IngestError;
use crate::read::{self, Line};
use crate::repeat;

/// Where an ingest resumes its transcript source.
pub(super) struct Resume {
    /// The generation it reads, at the position it reads on from.
    pub(super) source: Source,
    /// The index of the first line it reads.
    pub(super) index: usize,
    pub(super) new_generation: bool,
}

impl Resume {
    /// Where to resume the source `named`, whose bytes are `bytes`: past
    /// its position while its consumed prefix stands; else in a new
    /// generation, past the longest prefix equal by content to the
    /// earlier generation's ingested lines (REC-07). A `live` ingest
    /// starts no generation of a source a purge erased a line of that
    /// kept no `uuid`: it waits for `parinn ingest`.
    pub(super) fn find(
        store: &mut Store,
        named: &Named,
        bytes: &[u8],
        lines: &[Line<'_>],
        redactor: &Redactor,
        live: bool,
    ) -> Result<Self, IngestError> {
        let Some(source) = store.source(&named.path)? else {
            return Ok(Self {
                source: store.start_generation(&named.path, &named.directory)?,
                index: 0,
                new_generation: false,
            });
        };
        if continues(&source, bytes) {
            let offset = source.position.offset;
            let index = lines
                .iter()
                .position(|l| l.offset >= offset)
                .unwrap_or(lines.len());
            return Ok(Self {
                source,
                index,
                new_generation: false,
            });
        }
        // Bytes read before another ingest moved the position past their
        // end are no rewrite: the source only grew since (REC-06).
        if behind(&source, bytes, Path::new(&named.path)) {
            return Err(IngestError::Store(store::StoreError::PositionMoved {
                source: source.id,
            }));
        }
        if live && store.purged_without_uuid(&named.path)? {
            return Err(IngestError::Waits {
                name: named.name.clone(),
            });
        }
        let earlier = earlier_texts(store, &named.path)?;
        let same = lines
            .iter()
            .zip(&earlier)
            .take_while(|(line, text)| {
                repeat::same_content(&redactor.redact_line(line.text).text, text)
            })
            .count();
        // From the start it stands past those lines, so a read cut short
        // before it appends one records none of them again.
        let past = past_lines(same, lines, bytes);
        let source = store.start_generation_at(&named.path, &named.directory, past)?;

        Ok(Self {
            source,
            index: same,
            new_generation: true,
        })
    }
}

/// The position past the first `count` of `lines`, whose bytes are
/// `bytes`.
fn past_lines(count: usize, lines: &[Line<'_>], bytes: &[u8]) -> Position {
    let offset = count
        .checked_sub(1)
        .and_then(|i| lines.get(i))
        .map_or(0, |l| l.end);
    let consumed = bytes.get(..as_index(offset)).unwrap_or_default();

    Position {
        offset,
        prefix: Digest::of(&[consumed]),
        lines: count as u64,
        seen: 0,
    }
}

/// A byte offset as an index into the bytes it lies within.
pub(super) fn as_index(offset: u64) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

/// Whether `bytes` still begin with the prefix `source`'s position
/// consumed, the bytes of each purged line zeroed (SEC-31, REC-07).
pub(super) fn continues(source: &Source, bytes: &[u8]) -> bool {
    prefix_digest(bytes, source.position.offset, &source.purged)
        .is_some_and(|digest| digest == source.position.prefix)
}

/// Whether `bytes`, which end before `source`'s position, were read
/// before another ingest moved it: the source at `path` now reads on
/// from the prefix its position consumed. A source that cannot be read
/// again, or that no longer holds that prefix, was rewritten: REC-07's.
fn behind(source: &Source, bytes: &[u8], path: &Path) -> bool {
    bytes.len() < as_index(source.position.offset)
        && read::transcript(path).is_ok_and(|now| continues(source, &now))
}

/// The redacted lines the newest generation of the source at `path`
/// ingested, in order: those it skipped as equal to its predecessor's,
/// then its own.
fn earlier_texts(store: &Store, path: &str) -> Result<Vec<String>, IngestError> {
    let mut texts = Vec::new();
    for generation in store.generations(path)? {
        let placed = store.placed(generation.id)?;
        let kept = placed
            .first()
            .map_or(generation.position.lines, |p| p.place.line - 1);
        texts.truncate(as_index(kept));
        for p in &placed {
            texts.push(text_of(store, p)?);
        }
    }

    Ok(texts)
}

/// The redacted line the event `placed` holds, or, for a repeat
/// reference, the event it refers to; empty where purge removed it.
fn text_of(store: &Store, placed: &Placed) -> Result<String, IngestError> {
    let text = |address: Address| -> Result<Option<String>, IngestError> {
        Ok(store
            .event(address)?
            .and_then(|e| e.content)
            .and_then(|c| c["text"].as_str().map(str::to_owned)))
    };
    if placed.kind != EventKind::RepeatReference {
        return Ok(text(placed.address)?.unwrap_or_default());
    }
    let referred = store
        .event(placed.address)?
        .and_then(|e| e.content)
        .and_then(|c| c["repeats"].as_str().map(str::to_owned))
        .and_then(|a| Address::parse(&a).ok())
        .map(|(a, _)| a);

    Ok(referred
        .map(text)
        .transpose()?
        .flatten()
        .unwrap_or_default())
}

#[cfg(test)]
mod tests;
