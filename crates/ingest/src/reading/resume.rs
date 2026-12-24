//! Where an ingest goes on reading its transcript source: past its
//! position while the prefix it consumed stands (REC-03), else in a new
//! transcript generation (REC-07).

use std::path::Path;

use record::event::EventKind;
use record::id::Address;
use redaction::Redactor;
use store::source::Zeroed;
use store::{Placed, Position, Source, Store};

use super::Named;
use crate::held::{self, Text};
use crate::long_text::LongText;
use crate::survey::Survey;
use crate::{IngestError, read, repeat};

/// Where an ingest resumes its transcript source.
pub(super) struct Resume {
    /// The generation it reads, at the position it reads on from.
    pub(super) source: Source,
    pub(super) new_generation: bool,
}

impl Resume {
    /// Where to resume the source `named`, which `survey` surveyed: past
    /// its position while its consumed prefix stands; else in a new
    /// generation, past the longest prefix equal by content to the
    /// earlier generation's ingested lines (REC-07). A `live` ingest
    /// starts no generation of a source a purge erased a line of that
    /// kept no `uuid`: it waits for `parinn ingest`.
    pub(super) fn find(
        store: &mut Store,
        named: &Named,
        survey: &Survey,
        redactor: &Redactor,
        live: bool,
        spools: (&Path, usize),
    ) -> Result<Self, IngestError> {
        let Some(source) = store.source(&named.path)? else {
            return Ok(Self {
                source: store.start_generation(&named.path, &named.directory)?,
                new_generation: false,
            });
        };
        if continues(&source, survey)? {
            return Ok(Self {
                source,
                new_generation: false,
            });
        }
        // Bytes read before another ingest moved the position past their
        // end are no rewrite: the source only grew since (REC-06).
        if behind(&source, survey.len, survey.path())? {
            return Err(IngestError::Store(store::StoreError::PositionMoved {
                source: source.id,
            }));
        }
        if live && store.purged_without_uuid(&named.path)? {
            return Err(IngestError::Waits {
                name: named.name.clone(),
            });
        }
        // From the start it stands past those lines, so a read cut short
        // before it appends one records none of them again.
        let past = same_as_before(store, named, survey, redactor, spools)?;
        let source = store.start_generation_at(&named.path, &named.directory, past)?;

        Ok(Self {
            source,
            new_generation: true,
        })
    }
}

/// A byte offset as an index into the bytes it lies within.
pub(super) fn as_index(offset: u64) -> usize {
    usize::try_from(offset).unwrap_or(usize::MAX)
}

/// Whether the bytes `survey` read still begin with the prefix `source`'s
/// position consumed, the bytes of each purged line zeroed (SEC-31,
/// REC-07).
pub(super) fn continues(source: &Source, survey: &Survey) -> Result<bool, IngestError> {
    let offset = source.position.offset;
    if survey.len < offset {
        return Ok(false);
    }
    let mut hash = Zeroed::new(&source.purged);
    for chunk in survey.windows()? {
        let chunk = chunk?;
        if chunk.base >= offset {
            break;
        }
        chunk.hash(survey.path(), (chunk.base, offset), &mut hash)?;
    }

    Ok(hash.digest() == source.position.prefix)
}

/// Whether the `len` bytes read, which end before `source`'s position,
/// were read before another ingest moved it: the source at `path` now
/// reads on from the prefix its position consumed. A source that no
/// longer holds that prefix was rewritten: REC-07's. One that cannot be
/// read again is neither, and fails the ingest (I6).
fn behind(source: &Source, len: u64, path: &Path) -> Result<bool, IngestError> {
    let offset = source.position.offset;
    if len >= offset {
        return Ok(false);
    }
    let digest =
        read::prefix_digest(path, offset, &source.purged).map_err(|e| IngestError::Read {
            path: path.to_path_buf(),
            source: e,
        })?;

    Ok(digest == Some(source.position.prefix))
}

/// The position past the lines of `survey`'s source that are equal by
/// content, redacted, to those the newest generation of the source
/// `named` ingested (REC-07).
fn same_as_before(
    store: &Store,
    named: &Named,
    survey: &Survey,
    redactor: &Redactor,
    (spools, longest): (&Path, usize),
) -> Result<Position, IngestError> {
    let mut earlier = earlier_places(store, &named.path)?.into_iter();
    let mut hash = Zeroed::new(&[]);
    let mut position = Position::start();
    for chunk in survey.windows()? {
        let chunk = chunk?;
        for line in chunk.lines() {
            let Some(placed) = earlier.next() else {
                return Ok(position);
            };
            let was = text_of(store, &placed, longest)?;
            let same = match line.long {
                Some(long) => {
                    let (mut text, _) = LongText::redact(survey.path(), spools, &long, redactor)?;
                    repeat::same_content(&text.comparable()?, &was.comparable()?)
                }
                None => {
                    let now = redactor.redact_line(line.text).text;
                    if was.skeletal {
                        let now = Text {
                            text: now,
                            skeletal: false,
                        };
                        repeat::same_content(&now.comparable()?, &was.text)
                    } else {
                        repeat::same_content(&now, &was.text)
                    }
                }
            };
            if !same {
                return Ok(position);
            }
            chunk.hash(survey.path(), (line.offset, line.end), &mut hash)?;
            position = Position {
                offset: line.end,
                prefix: hash.digest(),
                lines: position.lines + 1,
                seen: 0,
            };
        }
    }

    Ok(position)
}

/// The places of the lines the newest generation of the source at `path`
/// ingested, in line order: those it skipped as equal to its
/// predecessor's, then its own.
fn earlier_places(store: &Store, path: &str) -> Result<Vec<Placed>, IngestError> {
    let mut places: Vec<Placed> = Vec::new();
    for generation in store.generations(path)? {
        let placed = store.placed(generation.id)?;
        let kept = placed
            .first()
            .map_or(generation.position.lines, |p| p.place.line - 1);
        places.truncate(as_index(kept));
        places.extend(placed);
    }

    Ok(places)
}

/// The redacted line the event `placed` holds, or, for a repeat
/// reference, the event it refers to; empty where purge removed it.
fn text_of(store: &Store, placed: &Placed, longest: usize) -> Result<Text, IngestError> {
    let empty = || Text {
        text: String::new(),
        skeletal: false,
    };
    let text = |address: Address| -> Result<Option<Text>, IngestError> {
        match store.held_line(address)? {
            Some(line) => Ok(held::text(address, line.content, longest)?),
            None => Ok(None),
        }
    };
    if placed.kind != EventKind::RepeatReference {
        return Ok(text(placed.address)?.unwrap_or_else(empty));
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
        .unwrap_or_else(empty))
}

#[cfg(test)]
mod tests;
