//! The append of a transcript line too long to hold (SEC-05): its event's
//! text is read from where it waits a chunk at a time, into the
//! commitment and the payload store's temporary file, so the row, the
//! payload's bytes, the commitment and the hash chain are those the same
//! content appended whole gets. Its preview and the text the search index
//! takes come from the head the event carries. And what a later ingest
//! reads of a line it recorded, without reading it whole.

use std::cmp::Ordering;
use std::io::{self, Read, Seek, SeekFrom, Write};

use record::canonical;
use record::commitment::{Commitment, Committing};
use record::event::Provenance;
use record::id::{Address, WriterId};
use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value};

use crate::source::{Place, Position};
use crate::{
    Along, Body, NewEvent, Out, PayloadReference, Store, StoreError, payload, refuse_unsupported,
    sql,
};

/// How many bytes of the text one read asks for.
const READ: usize = 64 << 10;

/// The text of a long line's event: redacted already, UTF-8, read from
/// its first byte as often as asked.
pub trait LongText: Read + Seek {}

impl<T: Read + Seek> LongText for T {}

/// What an event of a line holds, for an ingest that reads it again.
pub struct HeldLine {
    pub provenance: Provenance,
    pub content: HeldContent,
}

/// Where a line event's content is.
pub enum HeldContent {
    /// A purge erased it.
    Erased,
    /// In its row: its canonical encoding.
    Inline(String),
    /// In the payload store: its canonical encoding, of `size` bytes, to
    /// read from `bytes`.
    Payload { size: u64, bytes: Box<dyn Read> },
}

/// The columns [`Store::held_line`] reads.
const HELD: &str = "SELECT provenance, content, payload, payload_size FROM events
    WHERE writer = ?1 AND seq = ?2";

impl Store {
    /// What the event at `address` holds, its payload not yet read.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does, its row does not parse, or its payload
    /// cannot be opened.
    pub fn held_line(&self, address: Address) -> Result<Option<HeldLine>, StoreError> {
        refuse_unsupported(&self.conn, address.writer)?;
        let row = self
            .conn
            .query_row(
                HELD,
                params![address.writer.to_string(), sql(address.seq)],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                    ))
                },
            )
            .optional()?;
        let Some((provenance, content, name, size)) = row else {
            return Ok(None);
        };
        let corrupt = |what: &str| StoreError::Corrupt {
            address: Some(address),
            what: what.to_owned(),
        };
        let provenance = Provenance::parse(&provenance).ok_or_else(|| corrupt("provenance"))?;
        let content = match (content, name) {
            (Some(text), _) => HeldContent::Inline(text),
            (None, Some(name)) => HeldContent::Payload {
                size: size
                    .and_then(|s| u64::try_from(s).ok())
                    .ok_or_else(|| corrupt("payload_size"))?,
                bytes: self
                    .payloads
                    .open(&name)
                    .map_err(|source| StoreError::Payload { address, source })?,
            },
            (None, None) => HeldContent::Erased,
        };

        Ok(Some(HeldLine {
            provenance,
            content,
        }))
    }

    /// Appends the event `new` of one long line as
    /// [`append_lines_refusing`](Self::append_lines_refusing) appends a
    /// line, its whole text read from `text`; `new`'s content holds the
    /// text's head, at least its indexing cap and its preview.
    ///
    /// # Errors
    ///
    /// As `append_lines_refusing`, and fails when `text` cannot be read.
    #[expect(
        clippy::too_many_arguments,
        reason = "the appended line and what goes beside it share one source position transaction"
    )]
    pub fn append_long_line(
        &mut self,
        writer: WriterId,
        new: &NewEvent,
        text: &mut dyn LongText,
        place: &Place,
        close: bool,
        id: i64,
        position: &Position,
        along: Along<'_>,
    ) -> Result<Vec<Address>, StoreError> {
        self.append_source_lines(
            writer,
            std::slice::from_ref(new),
            Some(text),
            std::slice::from_ref(place),
            &[close],
            id,
            position,
            along,
        )
    }
}

impl Out<'_> {
    /// The commitment to the content of the event at `address`, whose
    /// text is `text`, and where that content goes: as for the same
    /// content held whole.
    pub(crate) fn long_body(
        &self,
        address: Address,
        new: &NewEvent,
        text: &mut dyn LongText,
    ) -> Result<(Commitment, Body), StoreError> {
        let failed = |source| StoreError::Payload { address, source };
        let (opening, closing) = around(&new.content).map_err(StoreError::Encoding)?;
        let mut committing = Committing::new(&new.commitment_key);
        let mut size = 0;
        encoded((&opening, &closing), text, &mut |piece| {
            committing.update(piece);
            size += piece.len();
            Ok(())
        })
        .map_err(failed)?;
        let commitment = committing.finish();
        if size <= self.threshold {
            let mut whole = String::with_capacity(size);
            encoded((&opening, &closing), text, &mut |piece| {
                whole.push_str(piece);
                Ok(())
            })
            .map_err(failed)?;
            return Ok((commitment, Body::Inline(whole)));
        }
        let reference = PayloadReference {
            name: payload::name(&new.commitment_key),
            size: size as u64,
            preview: payload::preview(&new.content, ""),
        };
        self.payloads
            .write_with(&reference.name, &mut |file: &mut dyn Write| {
                encoded((&opening, &closing), text, &mut |piece| {
                    file.write_all(piece.as_bytes())
                })
            })
            .map_err(failed)?;

        Ok((commitment, Body::Payload(reference)))
    }
}

/// The member the text of a long line is.
const TEXT: &str = "text";

/// What `content`'s canonical encoding holds before the value of its
/// `text` and after it: the members that sort before it and those that
/// sort after, as the encoding orders them.
fn around(content: &Value) -> Result<(String, String), canonical::Error> {
    let order = |name: &str| name.encode_utf16().cmp(TEXT.encode_utf16());
    let members = |side: Ordering| -> Result<String, canonical::Error> {
        let kept: Map<String, Value> = content
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(name, _)| order(name) == side)
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let encoded = canonical::encode(&Value::Object(kept))?;

        Ok(encoded[1..encoded.len() - 1].to_owned())
    };
    let (before, after) = (members(Ordering::Less)?, members(Ordering::Greater)?);
    let comma = |side: &str| if side.is_empty() { "" } else { "," };

    Ok((
        format!("{{{before}{}\"{TEXT}\":\"", comma(&before)),
        format!("\"{}{after}}}", comma(&after)),
    ))
}

/// Hands `take` the canonical encoding that opens with `opening`, holds
/// the text of `text` and ends with `closing`, a piece at a time.
fn encoded(
    (opening, closing): (&str, &str),
    text: &mut dyn LongText,
    take: &mut dyn FnMut(&str) -> io::Result<()>,
) -> io::Result<()> {
    take(opening)?;
    text.seek(SeekFrom::Start(0))?;
    let mut buffer = vec![0; READ];
    let mut held = 0;
    let mut escaped = String::new();
    loop {
        let n = text.read(&mut buffer[held..])?;
        held += n;
        let whole = match std::str::from_utf8(&buffer[..held]) {
            Ok(piece) => piece.len(),
            Err(e) if n > 0 && e.error_len().is_none() => e.valid_up_to(),
            Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e)),
        };
        escaped.clear();
        let piece = std::str::from_utf8(&buffer[..whole])
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        canonical::write_fragment(piece, &mut escaped);
        take(&escaped)?;
        buffer.copy_within(whole..held, 0);
        held -= whole;
        if n == 0 {
            break;
        }
    }

    take(closing)
}

#[cfg(test)]
mod tests;
