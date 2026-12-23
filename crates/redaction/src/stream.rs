//! A line redacted a piece at a time, for a line too long to hold
//! (SEC-05), to what [`Redactor::redact_line`] makes of it: each string
//! literal and each stretch between two is redacted on its own, one that
//! fits in a buffer by that very code, a longer one in two passes.
//!
//! The first pass reads the piece a window at a time and finds every
//! match longer than the overlap, however far apart it starts and ends
//! ([`far`](crate::far)); the second writes it, redacted, a buffer at a
//! time ([`stretch`](crate::stretch)). A string's escapes are decoded and
//! written again as they come; a string no rule matches is copied byte
//! for byte, and one that is no JSON string is redacted as it stands. The
//! piece is read again from where it lies, so nothing of it is written
//! anywhere before it is redacted.
//!
//! Where a cut may have let a pattern match what the second pass had
//! written by then, that part is walked again on its own, and if it did,
//! the piece is written anew. Together these readings come to no more
//! than the redaction scan limit: past it nothing of that string or
//! stretch is written but the limit's marker, counted (I6).
//!
//! Residual difference: a match that only a cut before it lets start, and
//! one that only a cut after it lets end, may overlap in the same stretch.
//! When matches they uncover in turn overlap them too, and one of them all
//! is longer than the overlap, a part of the shorter may stay, more may be
//! redacted, or a marker may name another rule. It takes a pattern of the
//! principal's that looks around: a boundary a match of a built-in rule
//! ends at is there in the whole text too.

use std::borrow::Cow;
use std::fmt;
use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};

use crate::far::{Doubt, Far};
use crate::stretch::Stretch;
use crate::windows::{Edge, Windows};
use crate::{Redactor, SCAN_LIMIT_MARKER};

/// How much of a long piece is held at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunking {
    /// The bytes each step moves past, at least one.
    pub chunk: usize,
    /// The bytes kept in sight past a match, at least one: a match longer
    /// than this is found in a pass of its own.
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

/// Where a redacted line is written: a writer that can take back what
/// it wrote past a mark.
pub trait Sink: Write {
    /// Where it stands.
    ///
    /// # Errors
    ///
    /// Fails when it cannot tell.
    fn mark(&mut self) -> io::Result<u64>;

    /// Takes back everything written past `mark`.
    ///
    /// # Errors
    ///
    /// Fails when it cannot.
    fn rewind_to(&mut self, mark: u64) -> io::Result<()>;
}

impl Sink for Cursor<Vec<u8>> {
    fn mark(&mut self) -> io::Result<u64> {
        Ok(self.position())
    }

    fn rewind_to(&mut self, mark: u64) -> io::Result<()> {
        self.set_position(mark);
        self.get_mut()
            .truncate(usize::try_from(mark).unwrap_or(usize::MAX));
        Ok(())
    }
}

impl Sink for std::fs::File {
    fn mark(&mut self) -> io::Result<u64> {
        self.stream_position()
    }

    fn rewind_to(&mut self, mark: u64) -> io::Result<()> {
        self.set_len(mark)?;
        self.seek(SeekFrom::Start(mark)).map(drop)
    }
}

/// What redacting a line found: [`crate::Redacted`] but for its text,
/// which went to the sink.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scrubbed {
    /// One rule name per marker, in the order they appear.
    pub rules: Vec<String>,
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

/// The failure of a line that is not UTF-8.
pub(crate) fn not_utf8(e: std::str::Utf8Error) -> Halt {
    Halt::Failed(StreamError::Read(io::Error::new(
        io::ErrorKind::InvalidData,
        e,
    )))
}

/// How many bytes of the line one read asks for.
const READ: usize = 64 << 10;

impl Redactor {
    /// The line `source` holds, from its first byte to its end, redacted
    /// into `sink`, holding about a buffer of `chunking` at a time.
    ///
    /// # Errors
    ///
    /// Fails when `source` cannot be read or sought, `sink` cannot be
    /// written, or the line is not UTF-8.
    pub fn redact_stream<R: Read + Seek>(
        &self,
        source: &mut R,
        sink: &mut dyn Sink,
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
    sink: &'s mut dyn Sink,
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
        let text = std::str::from_utf8(&held)
            .map_err(|e| StreamError::Read(io::Error::new(io::ErrorKind::InvalidData, e)))?;
        let redacted = if self.piece.literal {
            self.redactor.redact_literal(text)
        } else {
            self.redactor.redact_text(text)
        };
        self.out.rules.extend(redacted.rules);
        self.out.limited |= redacted.limited;

        self.sink
            .write_all(redacted.text.as_bytes())
            .map_err(StreamError::Write)
    }

    /// Writes the piece, too long to hold, from `source`. Returns the
    /// line's offset past it.
    fn long<R: Read + Seek>(&mut self, source: &mut R) -> Result<u64, StreamError> {
        let Piece { literal, start, .. } = self.piece;
        self.piece.held = Vec::new();
        let mut text = Windows::new(source, literal, start, self.chunking.whole());
        let mark = self.sink.mark().map_err(StreamError::Write)?;
        loop {
            match self.redact(&mut text, mark) {
                Ok(end) => return Ok(end),
                Err(Halt::Failed(e)) => return Err(e),
                // A literal that is no JSON string is redacted as it
                // stands.
                Err(_) => text.as_it_stands(),
            }
        }
    }

    /// Writes `text` past `mark`, or the scan limit marker in its place.
    /// Returns the line's offset past it.
    fn redact<R: Read + Seek>(
        &mut self,
        text: &mut Windows<'_, R>,
        mark: u64,
    ) -> Result<u64, Halt> {
        match self.exactly(text, mark) {
            Err(Halt::Limited) => {
                let end = text.past()?;
                self.rewind(mark)?;
                self.out.limited = true;
                let quote = if self.piece.literal { "\"" } else { "" };
                self.write(&format!("{quote}{SCAN_LIMIT_MARKER}{quote}"))?;
                Ok(end)
            }
            done => done.and_then(|()| text.past()),
        }
    }

    /// Writes `text` past `mark`, redacted as if it were held whole.
    fn exactly<R: Read + Seek>(
        &mut self,
        text: &mut Windows<'_, R>,
        mark: u64,
    ) -> Result<(), Halt> {
        let redactor = self.redactor;
        let mut far = Far::new(&redactor.rules, self.chunking.overlap)?;
        far.find(text)?;
        loop {
            self.rewind(mark)?;
            let (rules, doubts) = self.pass(text, &mut far)?;
            if far.settle(text, doubts)? {
                continue;
            }
            if rules.is_empty() && text.decoded() {
                // No rule matched: the literal stays byte for byte.
                self.rewind(mark)?;
                return text.copy(|part| self.sink.write_all(part));
            }
            self.out.rules.extend(rules);
            return Ok(());
        }
    }

    /// Writes `text`, redacted, with what is known `far` in it. Returns
    /// the rule of each marker, and what is in doubt.
    fn pass<R: Read + Seek>(
        &mut self,
        text: &mut Windows<'_, R>,
        far: &mut Far<'_>,
    ) -> Result<(Vec<String>, Vec<Doubt>), Halt> {
        far.takes_all()?;
        let decoded = text.decoded();
        let quote = if decoded { "\"" } else { "" };
        self.write(quote)?;
        let mut stretch = Stretch::new(self.redactor, far, self.chunking);
        let emit = &mut |part: &str| self.write(&escaped(part, decoded));
        for k in 0.. {
            let window = text.window(k)?;
            stretch.push(&window.bytes[window.carried..], emit)?;
            if window.end {
                break;
            }
        }
        stretch.finish(emit)?;
        let Stretch { rules, doubts, .. } = stretch;
        self.write(quote)?;

        Ok((rules, doubts))
    }

    fn write(&mut self, text: &str) -> Result<(), Halt> {
        let written = self.sink.write_all(text.as_bytes());

        Ok(written.map_err(StreamError::Write)?)
    }

    fn rewind(&mut self, mark: u64) -> Result<(), Halt> {
        Ok(self.sink.rewind_to(mark).map_err(StreamError::Write)?)
    }
}

/// `text`, escaped as inside a JSON string when it is `decoded` from one.
fn escaped(text: &str, decoded: bool) -> Cow<'_, str> {
    if !decoded {
        return Cow::Borrowed(text);
    }
    let mut quoted = serde_json::Value::from(text).to_string();
    quoted.pop();
    quoted.remove(0);

    Cow::Owned(quoted)
}

#[cfg(test)]
mod tests;
