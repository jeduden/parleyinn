//! A line redacted a piece at a time, for a line too long to hold
//! (SEC-05), to what [`Redactor::redact_line`] makes of it: each string
//! literal and each stretch between two is redacted on its own, one that
//! fits in a buffer by that very code.
//!
//! A longer one is never held. Every match in it is found first, however
//! far apart it starts and ends ([`every_match`]), and only then is it
//! written, once, each match as its marker. A string's escapes are decoded
//! and written again as they come; a string no rule matches is copied byte
//! for byte, and one that is no JSON string is redacted as it stands. The
//! piece is read again from where it lies, so nothing of it is written
//! anywhere before it is redacted.
//!
//! Past the redaction scan limit nothing of that string or stretch is
//! written but the limit's marker, counted (I6).

use std::fmt;
use std::io::{self, Read, Seek, SeekFrom, Write};

use crate::find::every_match;
use crate::markers::Markers;
use crate::rule_names::RuleNames;
use crate::windows::{Edge, Windows};
use crate::{Match, Redacted, Redactor, SCAN_LIMIT_MARKER};

/// How much of a long piece is held at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunking {
    /// The bytes each step moves past, at least one.
    pub chunk: usize,
    /// The bytes kept in sight past where a match starts, at least one: a
    /// rule that can match more is walked over the piece on its own.
    pub overlap: usize,
}

impl Default for Chunking {
    fn default() -> Self {
        Self {
            chunk: 4 << 20,
            overlap: 1 << 20,
        }
    }
}

impl Chunking {
    /// The longest piece redacted whole.
    pub(crate) fn whole(self) -> usize {
        self.chunk.saturating_add(self.overlap.saturating_mul(2))
    }
}

/// What redacting a line found: [`crate::Redacted`] but for its text,
/// which went to the sink.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scrubbed {
    /// One rule name per marker, in the order they appear.
    pub rules: RuleNames,
    /// Whether the redaction scan limit was reached somewhere.
    pub limited: bool,
}

/// Why a line was not redacted.
#[derive(Debug)]
pub enum StreamError {
    /// The line could not be read, or is not UTF-8.
    Read(io::Error),
    /// What it was redacted to could not be written.
    Write(io::Error),
}

impl fmt::Display for StreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(_) => write!(f, "read the line to redact"),
            Self::Write(_) => write!(f, "write the redacted line"),
        }
    }
}

impl std::error::Error for StreamError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        let (Self::Read(e) | Self::Write(e)) = self;

        Some(e)
    }
}

/// What ends the redaction of a long piece before its end.
#[derive(Debug)]
pub(crate) enum Halt {
    Failed(StreamError),
    /// The literal is no JSON string.
    NotJson,
    /// The redaction scan limit was reached.
    Limited,
}

impl From<StreamError> for Halt {
    fn from(e: StreamError) -> Self {
        Self::Failed(e)
    }
}

impl From<Halt> for StreamError {
    /// The failure of a piece while it is written: it was read to its end
    /// before.
    fn from(halt: Halt) -> Self {
        match halt {
            Halt::Failed(e) => e,
            Halt::NotJson | Halt::Limited => Self::Read(io::Error::new(
                io::ErrorKind::InvalidData,
                "the line is not what it was when it was read before",
            )),
        }
    }
}

/// The whole characters of `bytes`, of which the text's next bytes may
/// complete the last, unless it is the `end` of the text.
pub(crate) fn characters(bytes: &[u8], end: bool) -> Result<&str, Halt> {
    match std::str::from_utf8(bytes) {
        Err(e) if !end && e.error_len().is_none() => {
            Ok(std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or_default())
        }
        text => Ok(text.map_err(not_utf8)?),
    }
}

/// The failure of a line that is not UTF-8.
fn not_utf8(e: std::str::Utf8Error) -> StreamError {
    StreamError::Read(io::Error::new(io::ErrorKind::InvalidData, e))
}

/// How many bytes of the line one read asks for.
const READ: usize = 64 << 10;

impl Redactor {
    /// The line `source` holds, from its first byte to its end, redacted
    /// into `sink`, holding about a buffer of `chunking` at a time.
    ///
    /// `source` must give the same bytes however often they are read: a
    /// long string or stretch is read to find what to redact in it, and
    /// again to write it.
    ///
    /// # Errors
    ///
    /// Fails when `source` cannot be read or sought, `sink` cannot be
    /// written, or the line is not UTF-8.
    pub fn redact_stream<R: Read + Seek>(
        &self,
        source: &mut R,
        sink: &mut dyn Write,
        chunking: Chunking,
    ) -> Result<Scrubbed, StreamError> {
        let mut line = Line {
            redactor: self,
            chunking: Chunking {
                chunk: chunking.chunk.max(1),
                overlap: chunking.overlap.max(1),
            },
            sink,
            piece: Piece::new(false, 0),
            out: Scrubbed::default(),
        };
        let mut buffer = vec![0; READ];
        let mut at = 0u64;
        loop {
            source
                .seek(SeekFrom::Start(at))
                .map_err(StreamError::Read)?;
            let n = source.read(&mut buffer).map_err(StreamError::Read)?;
            if n == 0 {
                break;
            }
            at = line.take(source, &buffer[..n], at)?;
        }
        line.close()?;

        Ok(line.out)
    }
}

/// The piece being read: a string literal, its quotes included, or a
/// stretch between two.
struct Piece {
    literal: bool,
    /// Its offset in the line.
    start: u64,
    edge: Edge,
    /// Its bytes, while they fit a buffer.
    held: Vec<u8>,
}

impl Piece {
    fn new(literal: bool, start: u64) -> Self {
        Self {
            literal,
            start,
            edge: Edge::new(literal),
            held: Vec::new(),
        }
    }
}

struct Line<'r, 's> {
    redactor: &'r Redactor,
    chunking: Chunking,
    sink: &'s mut dyn Write,
    piece: Piece,
    out: Scrubbed,
}

impl Line<'_, '_> {
    /// Takes the next `bytes` of the line, which start at `at`. Returns
    /// where the line is to be read on: past them, or past a long piece.
    fn take<R: Read + Seek>(
        &mut self,
        source: &mut R,
        bytes: &[u8],
        at: u64,
    ) -> Result<u64, StreamError> {
        let mut from = 0;
        while from < bytes.len() {
            let (n, ends) = self.piece.edge.within(&bytes[from..]);
            self.piece.held.extend_from_slice(&bytes[from..from + n]);
            from += n;
            let literal = self.piece.literal;
            if self.piece.held.len() > self.chunking.whole() {
                let end = self.long(source)?;
                self.piece = Piece::new(!literal, end);
                return Ok(end);
            }
            if ends {
                self.close()?;
                self.piece = Piece::new(!literal, at + from as u64);
            }
        }

        Ok(at + bytes.len() as u64)
    }

    /// Writes the piece, which is held whole.
    fn close(&mut self) -> Result<(), StreamError> {
        let held = std::mem::take(&mut self.piece.held);
        let text = std::str::from_utf8(&held).map_err(not_utf8)?;
        let mut redacted = Redacted::default();
        if self.piece.literal {
            self.redactor.literal_into(text, &mut redacted);
        } else {
            self.redactor.text_into(text, &mut redacted);
        }
        self.out.rules.append(redacted.rules);
        self.out.limited |= redacted.limited;

        self.write(&redacted.text)
    }

    /// Writes the piece, too long to hold, from `source`. Returns the
    /// line's offset past it.
    fn long<R: Read + Seek>(&mut self, source: &mut R) -> Result<u64, StreamError> {
        let Piece { literal, start, .. } = self.piece;
        self.piece.held = Vec::new();
        let mut text = Windows::new(source, literal, start, self.chunking.chunk);
        let mut found = every_match(self.redactor, &mut text, self.chunking);
        if matches!(found, Err(Halt::NotJson)) {
            // Redacted as it stands, like one that is held whole.
            text.as_it_stands();
            found = every_match(self.redactor, &mut text, self.chunking);
        }
        match found {
            Ok(found) if found.is_empty() => text.copy(|part| self.sink.write_all(part))?,
            Ok(found) => self.mark(&mut text, &found)?,
            Err(Halt::Limited) => self.limit()?,
            Err(halt) => return Err(halt.into()),
        }

        Ok(text.past()?)
    }

    /// Writes `text` with the marker of each match `found` in its place.
    fn mark<R: Read + Seek>(
        &mut self,
        text: &mut Windows<'_, R>,
        found: &[Match],
    ) -> Result<(), StreamError> {
        let decoded = text.decoded();
        let quote = if decoded { "\"" } else { "" };
        let mut markers = Markers::new(&self.redactor.rules, found);
        let mut out = String::from(quote);
        for k in 0.. {
            let window = text.window(k)?;
            let rest = characters(window.part((markers.at(), u64::MAX)), window.end)?;
            markers.write(rest, decoded, &mut out, &mut self.out.rules);
            if window.end {
                break;
            }
            self.write(&out)?;
            out.clear();
        }
        out.push_str(quote);

        self.write(&out)
    }

    /// Writes the marker of the scan limit in place of the piece.
    fn limit(&mut self) -> Result<(), StreamError> {
        self.out.limited = true;
        let quote = if self.piece.literal { "\"" } else { "" };

        self.write(&format!("{quote}{SCAN_LIMIT_MARKER}{quote}"))
    }

    fn write(&mut self, text: &str) -> Result<(), StreamError> {
        self.sink
            .write_all(text.as_bytes())
            .map_err(StreamError::Write)
    }
}

#[cfg(test)]
mod tests;
