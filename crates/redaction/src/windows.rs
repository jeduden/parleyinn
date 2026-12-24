//! A long piece of a line read a window at a time from where it lies, and
//! any window again (SEC-05): what the piece decodes to is never held
//! whole, and never written before every match in it is found.

use std::io::{self, Read, Seek, SeekFrom};

use crate::index;
use crate::json_string::{Fed, StringDecoder};
use crate::stream::{Halt, StreamError};
use crate::walk::{CONTEXT, View};

/// Where a piece of a line ends: a string literal past the quote that
/// closes it, a stretch between two before the quote that opens the next.
#[derive(Debug, Clone, Default)]
pub(crate) struct Edge {
    literal: bool,
    /// Whether the literal's opening quote is read.
    opened: bool,
    /// Whether its last byte was a `\` that escapes the next.
    escaped: bool,
}

impl Edge {
    pub(crate) fn new(literal: bool) -> Self {
        Self {
            literal,
            ..Self::default()
        }
    }

    /// How many of `bytes`, which come next, are the piece's, and whether
    /// it ends there.
    pub(crate) fn within(&mut self, bytes: &[u8]) -> (usize, bool) {
        if !self.literal {
            let quote = bytes.iter().position(|&b| b == b'"');
            return (quote.unwrap_or(bytes.len()), quote.is_some());
        }
        for (i, &b) in bytes.iter().enumerate() {
            match b {
                _ if self.escaped => self.escaped = false,
                b'\\' => self.escaped = true,
                b'"' if self.opened => return (i + 1, true),
                b'"' => self.opened = true,
                _ => {}
            }
        }

        (bytes.len(), false)
    }
}

/// How a piece's bytes are read as text.
#[derive(Debug, Clone)]
enum Reading {
    /// A string literal past its opening quote, decoded.
    Decoded(StringDecoder),
    /// As the bytes stand, to the piece's edge.
    Standing(Edge),
}

impl Reading {
    /// Appends what `bytes` read as; whether the text ends in them, and
    /// after how many.
    fn feed(&mut self, bytes: &[u8], out: &mut Vec<u8>) -> Result<(usize, bool), Halt> {
        match self {
            Self::Decoded(decoder) => match decoder.feed(bytes, out) {
                Fed::More => Ok((bytes.len(), false)),
                Fed::Closed(n) => Ok((n, true)),
                Fed::Invalid => Err(Halt::NotJson),
            },
            Self::Standing(edge) => {
                let (n, ends) = edge.within(bytes);
                out.extend_from_slice(&bytes[..n]);
                Ok((n, ends))
            }
        }
    }
}

/// Where a window is read from, and what it carries over.
#[derive(Debug, Clone)]
struct Mark {
    /// Its first unread byte in the line.
    line: u64,
    reading: Reading,
    /// The text's offset it starts at.
    base: u64,
    /// The end of the window before it.
    tail: Vec<u8>,
}

/// A stretch of a piece's text, the bytes around a walk's place among
/// them.
#[derive(Debug)]
pub(crate) struct Window {
    pub(crate) bytes: Vec<u8>,
    /// The text's offset it starts at.
    pub(crate) base: u64,
    /// Whether the text ends with it.
    pub(crate) end: bool,
}

impl Window {
    /// The text's offset past it.
    pub(crate) fn past(&self) -> u64 {
        self.base + self.bytes.len() as u64
    }

    /// What it holds of the text from `from` to `to`; nothing when that
    /// starts past it.
    pub(crate) fn part(&self, (from, to): (u64, u64)) -> &[u8] {
        let index = |at: u64| index(at.saturating_sub(self.base));

        self.bytes
            .get(index(from)..index(to.min(self.past())))
            .unwrap_or_default()
    }

    /// What it holds of the text from `from` to `to`, seen as a text of
    /// its own.
    pub(crate) fn view(&self, (from, to): (u64, u64)) -> View<'_> {
        View {
            bytes: self.part((from, to)),
            base: self.base.max(from) - from,
            end: self.end || to <= self.past(),
        }
    }
}

/// How many bytes of the line one window reads at most, and at least.
const MOST: usize = 64 << 10;
const LEAST: usize = 32;

/// A long piece's text, a window at a time.
pub(crate) struct Windows<'s, R> {
    source: &'s mut R,
    literal: bool,
    /// The piece's offset in the line.
    start: u64,
    size: usize,
    /// Every window found so far, in order, the first that is not read
    /// yet among them.
    marks: Vec<Mark>,
    /// Where the piece ends in the line, and where its text does, once
    /// its last window is read.
    ends: Option<(u64, u64)>,
}

impl<'s, R: Read + Seek> Windows<'s, R> {
    /// The piece of `source` from `start`, a string literal decoded, in
    /// windows of about `size` bytes.
    pub(crate) fn new(source: &'s mut R, literal: bool, start: u64, size: usize) -> Self {
        let mut windows = Self {
            source,
            literal,
            start,
            size: size.clamp(LEAST, MOST),
            marks: Vec::new(),
            ends: None,
        };
        if literal {
            windows.read_as(start + 1, Reading::Decoded(StringDecoder::default()));
        } else {
            windows.as_it_stands();
        }

        windows
    }

    /// Reads the piece as its bytes stand from here on.
    pub(crate) fn as_it_stands(&mut self) {
        self.read_as(self.start, Reading::Standing(Edge::new(self.literal)));
    }

    fn read_as(&mut self, line: u64, reading: Reading) {
        self.ends = None;
        self.marks = vec![Mark {
            line,
            reading,
            base: 0,
            tail: Vec::new(),
        }];
    }

    /// Whether the text is what a string literal decodes to.
    pub(crate) fn decoded(&self) -> bool {
        matches!(
            self.marks.first(),
            Some(Mark {
                reading: Reading::Decoded(_),
                ..
            })
        )
    }

    /// The window `k`, once every window before it was read.
    pub(crate) fn window(&mut self, k: usize) -> Result<Window, Halt> {
        let mark = self.marks[k].clone();
        let mut read = Vec::with_capacity(self.size);
        self.source
            .seek(SeekFrom::Start(mark.line))
            .map_err(StreamError::Read)?;
        (&mut *self.source)
            .take(self.size as u64)
            .read_to_end(&mut read)
            .map_err(StreamError::Read)?;
        let mut reading = mark.reading;
        let mut bytes = mark.tail;
        let (n, ends) = reading.feed(&read, &mut bytes)?;
        let last = read.len() < self.size;
        if last && !ends && matches!(reading, Reading::Decoded(_)) {
            // The line ends before the literal does.
            return Err(Halt::NotJson);
        }
        let line = mark.line + n as u64;
        let end = ends || last;
        if end {
            self.ends = Some((line, mark.base + bytes.len() as u64));
        } else if k + 1 == self.marks.len() {
            let keep = bytes.len().saturating_sub(2 * CONTEXT);
            self.marks.push(Mark {
                line,
                reading,
                base: mark.base + keep as u64,
                tail: bytes[keep..].to_vec(),
            });
        }

        Ok(Window {
            bytes,
            base: mark.base,
            end,
        })
    }

    /// The last window read so far that holds the place `at` of the text
    /// that starts at `from`, with what a look-around there reads.
    pub(crate) fn holding(&self, at: u64, from: u64) -> usize {
        let base = at.saturating_sub(CONTEXT as u64).max(from);

        self.marks
            .partition_point(|mark| mark.base <= base)
            .saturating_sub(1)
    }

    /// The text's offset the window `k` starts at.
    pub(crate) fn base(&self, k: usize) -> u64 {
        self.marks[k].base
    }

    /// The line's offset past the piece.
    pub(crate) fn past(&mut self) -> Result<u64, Halt> {
        Ok(self.ends()?.0)
    }

    /// How long the text is.
    pub(crate) fn length(&mut self) -> Result<u64, Halt> {
        Ok(self.ends()?.1)
    }

    /// Where the piece and its text end, reading on to there when no window
    /// has yet.
    fn ends(&mut self) -> Result<(u64, u64), Halt> {
        loop {
            if let Some(ends) = self.ends {
                return Ok(ends);
            }
            self.window(self.marks.len() - 1)?;
        }
    }

    /// Hands `take` the bytes of the piece as they stand, a read at a
    /// time.
    pub(crate) fn copy(
        &mut self,
        mut take: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), StreamError> {
        let past = self.past()?;
        self.source
            .seek(SeekFrom::Start(self.start))
            .map_err(StreamError::Read)?;
        let mut left = (&mut *self.source).take(past - self.start);
        let mut buffer = vec![0; MOST];
        loop {
            let n = left.read(&mut buffer).map_err(StreamError::Read)?;
            if n == 0 {
                return Ok(());
            }
            take(&buffer[..n]).map_err(StreamError::Write)?;
        }
    }
}

#[cfg(test)]
mod tests;
