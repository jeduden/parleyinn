//! A line redacted a piece at a time, for a line too long to hold
//! (SEC-05), to what [`Redactor::redact_line`] makes of it: each string
//! literal and each stretch between two is redacted on its own, one that
//! fits in a buffer by that very code, a longer one a buffer at a time.
//!
//! A buffer holds a chunk and twice the overlap. A match is cut only
//! once all of it, and the overlap after it, is in sight; one that runs
//! on grows the buffer up to [`Chunking::cap`], past which nothing of
//! that string or stretch is written but the scan limit marker, counted
//! as a text past the scan limit is (I6). A string's escapes are decoded
//! and written again as they come; a string no rule matches is copied
//! byte for byte, and one that is no JSON string is redacted as it
//! stands. A long string is scanned once, so it reaches the scan limit
//! only where a stretch between two matches does.
//!
//! Residual limit: a match longer than the overlap of which no part that
//! matches by itself is in a buffer can be missed, in a string or a
//! stretch longer than a buffer. Every built-in rule matches by its
//! first few hundred bytes; a principal's redaction pattern that needs
//! more than the overlap to match at all does not.

use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};

use crate::json_string::{Fed, StringDecoder};
use crate::rule::RedactionRule;
use crate::{Redactor, SCAN_LIMIT_MARKER};

/// How much of a long piece is held at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunking {
    /// The bytes each step moves past, at least one.
    pub chunk: usize,
    /// The bytes kept in sight past a match, at least one.
    pub overlap: usize,
    /// The most bytes a buffer grows to for one match.
    pub cap: usize,
}

impl Default for Chunking {
    fn default() -> Self {
        Self {
            chunk: 4 << 20,
            overlap: 1 << 20,
            cap: 32 << 20,
        }
    }
}

impl Chunking {
    /// The longest piece redacted whole.
    fn whole(self) -> usize {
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
    ) -> io::Result<Scrubbed> {
        let chunking = Chunking {
            chunk: chunking.chunk.max(1),
            overlap: chunking.overlap.max(1),
            ..chunking
        };
        let mut line = Line {
            redactor: self,
            chunking,
            sink,
            piece: Piece::new(false, 0),
            out: Scrubbed::default(),
        };
        let mut buffer = vec![0; READ];
        let mut at = 0u64;
        source.seek(SeekFrom::Start(0))?;
        loop {
            let n = source.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            line.take(source, &buffer[..n], at)?;
            at += n as u64;
            source.seek(SeekFrom::Start(at))?;
        }
        line.close(source, at)?;

        Ok(line.out)
    }
}

/// The piece being read: a string literal, its quotes included, or a
/// stretch between two.
struct Piece {
    literal: bool,
    /// Its offset in the line.
    start: u64,
    /// Whether its last byte was a `\` that escapes the next.
    escaped: bool,
    /// Its bytes while they fit a buffer.
    held: Vec<u8>,
    long: Option<Long>,
}

impl Piece {
    fn new(literal: bool, start: u64) -> Self {
        Self {
            literal,
            start,
            escaped: false,
            held: Vec::new(),
            long: None,
        }
    }

    /// How many of `bytes` are this piece's, and whether it ends there.
    fn ends_in(&mut self, bytes: &[u8]) -> (usize, bool) {
        if !self.literal {
            let quote = bytes.iter().position(|&b| b == b'"');
            return (quote.unwrap_or(bytes.len()), quote.is_some());
        }
        // The opening quote does not close it.
        let skip = usize::from(self.held.is_empty() && self.long.is_none());
        for (i, &b) in bytes.iter().enumerate().skip(skip) {
            match b {
                _ if self.escaped => self.escaped = false,
                b'\\' => self.escaped = true,
                b'"' => return (i + 1, true),
                _ => {}
            }
        }

        (bytes.len(), false)
    }
}

/// A piece too long to hold, as it is redacted.
struct Long {
    /// Where the sink stood before it.
    mark: u64,
    stretch: Stretch,
    /// A literal's decoder, until it closes.
    decoder: Option<StringDecoder>,
    closed: bool,
    invalid: bool,
}

struct Line<'r, 's> {
    redactor: &'r Redactor,
    chunking: Chunking,
    sink: &'s mut dyn Sink,
    piece: Piece,
    out: Scrubbed,
}

impl Line<'_, '_> {
    /// Takes the next `bytes` of the line, which start at `at`.
    fn take<R: Read + Seek>(&mut self, source: &mut R, bytes: &[u8], at: u64) -> io::Result<()> {
        let mut from = 0;
        while from < bytes.len() {
            let (n, ends) = self.piece.ends_in(&bytes[from..]);
            self.feed(&bytes[from..from + n])?;
            from += n;
            if ends {
                let literal = self.piece.literal;
                let end = at + from as u64;
                self.close(source, end)?;
                self.piece = Piece::new(!literal, end);
            }
        }

        Ok(())
    }

    /// Adds `bytes` to the piece.
    fn feed(&mut self, bytes: &[u8]) -> io::Result<()> {
        if let Some(long) = &mut self.piece.long {
            return long.feed(self.redactor, self.chunking, self.sink, bytes);
        }
        self.piece.held.extend_from_slice(bytes);
        if self.piece.held.len() <= self.chunking.whole() {
            return Ok(());
        }
        let held = std::mem::take(&mut self.piece.held);
        let mut long = Long {
            mark: self.sink.mark()?,
            stretch: Stretch::new(self.chunking),
            decoder: self.piece.literal.then(StringDecoder::default),
            closed: false,
            invalid: false,
        };
        let body = if self.piece.literal {
            self.sink.write_all(b"\"")?;
            held.get(1..).unwrap_or_default()
        } else {
            &held
        };
        for part in body.chunks(READ) {
            long.feed(self.redactor, self.chunking, self.sink, part)?;
        }
        self.piece.long = Some(long);

        Ok(())
    }

    /// Writes what is left of the piece, which ends at `end`.
    fn close<R: Read + Seek>(&mut self, source: &mut R, end: u64) -> io::Result<()> {
        let literal = self.piece.literal;
        let Some(mut long) = self.piece.long.take() else {
            let held = std::mem::take(&mut self.piece.held);
            let text = utf8(&held)?;
            let redacted = if literal {
                self.redactor.redact_literal(text)
            } else {
                self.redactor.redact_text(text)
            };
            self.out.rules.extend(redacted.rules);
            self.out.limited |= redacted.limited;
            return self.sink.write_all(redacted.text.as_bytes());
        };
        if literal && (long.invalid || !long.closed) {
            return self.as_it_stands(source, long.mark, end);
        }
        let escaped = literal;
        long.stretch
            .finish(self.redactor, &mut |text| write(self.sink, text, escaped))?;
        if long.stretch.limited {
            return self.limit(long.mark, literal);
        }
        if literal && long.stretch.rules.is_empty() {
            // No rule matched: the literal stays byte for byte.
            self.sink.rewind_to(long.mark)?;
            return copy(source, self.piece.start, end, |part| {
                self.sink.write_all(part)
            });
        }
        self.out.rules.append(&mut long.stretch.rules);
        if literal {
            self.sink.write_all(b"\"")?;
        }

        Ok(())
    }

    /// A literal that is no JSON string, redacted as it stands.
    fn as_it_stands<R: Read + Seek>(
        &mut self,
        source: &mut R,
        mark: u64,
        end: u64,
    ) -> io::Result<()> {
        self.sink.rewind_to(mark)?;
        let mut stretch = Stretch::new(self.chunking);
        let (redactor, sink) = (self.redactor, &mut *self.sink);
        copy(source, self.piece.start, end, |part| {
            stretch.push(redactor, part, &mut |text| write(sink, text, false))
        })?;
        stretch.finish(redactor, &mut |text| write(sink, text, false))?;
        if stretch.limited {
            return self.limit(mark, true);
        }
        self.out.rules.append(&mut stretch.rules);

        Ok(())
    }

    /// Nothing of the piece past `mark` but the scan limit marker, a
    /// literal's written as a string.
    fn limit(&mut self, mark: u64, literal: bool) -> io::Result<()> {
        self.sink.rewind_to(mark)?;
        self.out.limited = true;
        let quote: &[u8] = if literal { b"\"" } else { b"" };
        self.sink.write_all(quote)?;
        self.sink.write_all(SCAN_LIMIT_MARKER.as_bytes())?;
        self.sink.write_all(quote)
    }
}

impl Long {
    fn feed(
        &mut self,
        redactor: &Redactor,
        chunking: Chunking,
        sink: &mut dyn Sink,
        bytes: &[u8],
    ) -> io::Result<()> {
        let Some(decoder) = &mut self.decoder else {
            return self
                .stretch
                .push(redactor, bytes, &mut |text| write(sink, text, false));
        };
        if self.invalid || self.closed {
            return Ok(());
        }
        let mut decoded = Vec::with_capacity(bytes.len().min(chunking.whole()));
        match decoder.feed(bytes, &mut decoded) {
            Fed::More => {}
            Fed::Closed(_) => self.closed = true,
            Fed::Invalid => {
                self.invalid = true;
                return Ok(());
            }
        }
        self.stretch
            .push(redactor, &decoded, &mut |text| write(sink, text, true))
    }
}

/// Writes `text`, escaped as inside a JSON string when `escaped`.
fn write(sink: &mut dyn Sink, text: &str, escaped: bool) -> io::Result<()> {
    if !escaped {
        return sink.write_all(text.as_bytes());
    }
    let quoted = serde_json::Value::from(text).to_string();

    sink.write_all(&quoted.as_bytes()[1..quoted.len() - 1])
}

/// Hands `take` the bytes of `source` from `start` to `end`, a read at a
/// time.
fn copy<R: Read + Seek>(
    source: &mut R,
    start: u64,
    end: u64,
    mut take: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    source.seek(SeekFrom::Start(start))?;
    let mut left = source.take(end - start);
    let mut buffer = vec![0; READ];
    loop {
        let n = left.read(&mut buffer)?;
        if n == 0 {
            return Ok(());
        }
        take(&buffer[..n])?;
    }
}

fn utf8(bytes: &[u8]) -> io::Result<&str> {
    std::str::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Takes what a redaction writes.
type Emit<'e> = dyn FnMut(&str) -> io::Result<()> + 'e;

/// One long text redacted a buffer at a time.
struct Stretch {
    chunking: Chunking,
    /// What is read and not yet written, after `lead` bytes written
    /// already and kept as what precedes it.
    buffer: Vec<u8>,
    lead: usize,
    /// Whether what is not yet written starts a stretch: a match was
    /// cut right before it.
    fresh: bool,
    /// How long the buffer is to be before it is scanned again.
    want: usize,
    rules: Vec<String>,
    limited: bool,
}

impl Stretch {
    fn new(chunking: Chunking) -> Self {
        Self {
            chunking,
            buffer: Vec::new(),
            lead: 0,
            fresh: false,
            want: chunking.whole(),
            rules: Vec::new(),
            limited: false,
        }
    }

    fn push(&mut self, redactor: &Redactor, bytes: &[u8], emit: &mut Emit<'_>) -> io::Result<()> {
        if self.limited {
            return Ok(());
        }
        self.buffer.extend_from_slice(bytes);
        while !self.limited && self.buffer.len() >= self.want {
            self.step(redactor, false, emit)?;
        }

        Ok(())
    }

    fn finish(&mut self, redactor: &Redactor, emit: &mut Emit<'_>) -> io::Result<()> {
        if self.limited {
            return Ok(());
        }

        self.step(redactor, true, emit)
    }

    /// Cuts every match in sight whole, writes what no later match can
    /// reach, and drops what is written; `end` when the text ends with
    /// the buffer.
    fn step(&mut self, redactor: &Redactor, end: bool, emit: &mut Emit<'_>) -> io::Result<()> {
        let buffer = std::mem::take(&mut self.buffer);
        let text = match std::str::from_utf8(&buffer) {
            Ok(text) => text,
            Err(e) if !end && e.error_len().is_none() => utf8(&buffer[..e.valid_up_to()])?,
            Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e)),
        };
        let overlap = self.chunking.overlap;
        let limit = if end {
            text.len()
        } else {
            boundary(text, text.len().saturating_sub(overlap))
        };
        let (start, waiting) = self.cut(redactor, text, limit, end, emit)?;
        if self.limited {
            return Ok(());
        }
        if end {
            return self.emit_stretch(redactor, text, start, text.len(), emit);
        }
        // What may still end a stretch a later match cuts is kept.
        let reach = waiting.unwrap_or(limit).saturating_sub(overlap);
        let upto = boundary(text, reach).max(start);
        emit(&text[start..upto])?;
        self.fresh &= upto == start;
        // With the character before it, which a word boundary reads.
        let keep = boundary(text, upto.saturating_sub(1));
        self.lead = upto - keep;
        self.buffer = buffer[keep..].to_vec();
        self.want = self
            .chunking
            .whole()
            .max(self.buffer.len() + self.chunking.chunk);
        if waiting.is_some() && self.buffer.len() > self.chunking.cap {
            self.limited = true;
            self.buffer = Vec::new();
        }

        Ok(())
    }

    /// Writes each stretch a confirmed match ends, and the match's
    /// marker. Returns where the stretch after the last starts, and
    /// where a match waits that is not all in sight.
    fn cut(
        &mut self,
        redactor: &Redactor,
        text: &str,
        limit: usize,
        end: bool,
        emit: &mut Emit<'_>,
    ) -> io::Result<(usize, Option<usize>)> {
        let rules = &redactor.rules;
        let mut next: Vec<_> = rules.iter().map(|r| r.next_span(text, self.lead)).collect();
        let mut start = self.lead;
        loop {
            let mut found = if self.fresh {
                uncovered(rules, text, start, &next)
            } else {
                vec![None; rules.len()]
            };
            for (span, at) in found.iter_mut().zip(&next) {
                *span = span.or(*at);
            }
            let first = found
                .iter()
                .enumerate()
                .filter_map(|(i, span)| span.map(|(s, e)| (s, i, e)))
                .min();
            let Some((at, rule, mut to)) = first.filter(|(at, ..)| end || *at < limit) else {
                return Ok((start, None));
            };
            merge(rules, text, &mut found, &mut to);
            if !end && to > limit {
                return Ok((start, Some(at)));
            }
            self.emit_stretch(redactor, text, start, at, emit)?;
            if self.limited {
                return Ok((start, None));
            }
            let name = rules[rule].name();
            emit(&format!("[REDACTED:{name}]"))?;
            self.rules.push(name.to_owned());
            (start, self.fresh) = (to, true);
            for (r, span) in rules.iter().zip(&mut next) {
                if span.is_some_and(|(s, _)| s < to) {
                    *span = r.next_span(text, to);
                }
            }
        }
    }

    /// The stretch of `text` from `start` that ends at `end`, redacted as
    /// a text that ends there.
    fn emit_stretch(
        &mut self,
        redactor: &Redactor,
        text: &str,
        start: usize,
        end: usize,
        emit: &mut Emit<'_>,
    ) -> io::Result<()> {
        // One a match cut starts as a text of its own; one partly
        // written already reads what precedes it.
        let (stretch, from) = if self.fresh {
            (&text[start..end], 0)
        } else {
            (&text[..end], start)
        };
        let (redacted, _) = redactor.redact_from(stretch, from);
        if redacted.limited {
            self.limited = true;
            return Ok(());
        }
        self.rules.extend(redacted.rules);

        emit(&redacted.text)
    }
}

/// The matches a cut uncovers: those that start right at `start`, within
/// the stretch the next of the `next` matches ends.
fn uncovered(
    rules: &[RedactionRule],
    text: &str,
    start: usize,
    next: &[Option<(usize, usize)>],
) -> Vec<Option<(usize, usize)>> {
    let bound = next.iter().flatten().map(|(s, _)| *s).min();
    let stretch = &text[start..bound.unwrap_or(text.len())];

    rules
        .iter()
        .map(|r| r.span_at_start(stretch).map(|n| (start, start + n)))
        .collect()
}

/// Grows `to`, where the first match ends, over every match of `found`
/// that overlaps it, taking each out of `found`.
fn merge(
    rules: &[RedactionRule],
    text: &str,
    found: &mut [Option<(usize, usize)>],
    to: &mut usize,
) {
    let mut grew = true;
    while grew {
        grew = false;
        for (rule, span) in rules.iter().zip(found.iter_mut()) {
            while let Some((_, e)) = span.filter(|(s, _)| *s < *to) {
                grew |= e > *to;
                *to = (*to).max(e);
                *span = rule.next_span(text, e);
            }
        }
    }
}

/// The last character boundary of `text` at or before `at`.
fn boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }

    at
}

#[cfg(test)]
mod tests;
