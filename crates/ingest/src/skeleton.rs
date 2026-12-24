//! The skeleton of a transcript line too long to hold (SEC-05): the line
//! with each string past a bound cut to its start, so the parser, the
//! classifier and every other reader of a line's structure read it as
//! they read any line. It is read a chunk at a time and never stored.
//!
//! - A cut string keeps its first [`PREFIX`] bytes, then [`CUT`] and the
//!   digest of the whole, so two lines differ where their strings do, and
//!   each command output marker the whole held, so a cut never raises a
//!   class (PRV-08). A string that itself holds [`CUT`] is cut whatever its
//!   length, so none kept whole reads as another one cut.
//! - The bound is past the longest hook input, so a prompt that could
//!   match a prompt commitment is not cut, unless the strings before it
//!   on its line already passed [`BUDGET`]; a prompt line that could
//!   match holds only text there, so that takes a line its harness did
//!   not write, and it is recorded as an `unmatched` prompt match.
//! - Whitespace between values is one space, which changes no value: a
//!   line of any length is compared by its values (REC-04, REC-07).
//! - A line that is no JSON, or whose structure is past what a skeleton
//!   holds, has none: it is recorded as `unparsed`, whole (REC-05), and
//!   the live ingest's scan for tool-use ids counts it.

use std::io::{self, Read};
use std::path::Path;

use provenance::COMMAND_OUTPUT;
use record::digest::{Digest, Running};
use redaction::json_string::{Fed, StringDecoder};
use serde_json::Value;

use crate::read::{self, Long};

/// The bytes of a string kept whole: twice the longest hook input.
const BOUND: usize = 2 << 20;
/// Once the strings kept whole pass this, each later one past
/// [`PREFIX`] is cut.
const BUDGET: usize = 4 << 20;
/// The bytes a cut string keeps.
const PREFIX: usize = 4 << 10;
/// What stands between those and the digest of the whole.
const CUT: &str = "\u{0}cut:";
/// The most values and members a skeleton holds.
const VALUES: usize = 1 << 18;
/// The most bytes a skeleton takes.
const LENGTH: usize = 16 << 20;
/// How many bytes one read asks for.
pub(crate) const READ: usize = 64 << 10;

/// What a long line was read as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Skeleton {
    /// Its skeleton; empty when the line has none.
    pub(crate) text: String,
    /// The digest of the line's bytes, its newline included.
    pub(crate) digest: Digest,
    /// Whether every byte of the line is UTF-8.
    pub(crate) utf8: bool,
}

impl Skeleton {
    /// The skeleton of the line `long` of the transcript at `path`.
    pub(crate) fn of(path: &Path, long: &Long) -> io::Result<Self> {
        Self::read(&mut read::range(path, long.offset, long.length)?)
    }

    /// The skeleton of the line `source` holds, its newline left out.
    pub(crate) fn read(source: &mut dyn Read) -> io::Result<Self> {
        let mut builder = Builder::default();
        let mut hash = Running::default();
        let mut utf8 = Utf8::default();
        let mut buffer = vec![0; READ];
        loop {
            let n = source.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            let chunk = &buffer[..n];
            hash.update(chunk);
            utf8.push(chunk);
            builder.push(chunk);
        }

        Ok(Self {
            text: builder.finish().unwrap_or_default(),
            digest: hash.digest(),
            utf8: utf8.valid(),
        })
    }
}

/// Whether bytes taken a chunk at a time are UTF-8.
#[derive(Debug, Default)]
struct Utf8 {
    /// The start of a character the next chunk completes.
    tail: Vec<u8>,
    broken: bool,
}

impl Utf8 {
    fn push(&mut self, chunk: &[u8]) {
        if self.broken {
            return;
        }
        let mut bytes = std::mem::take(&mut self.tail);
        bytes.extend_from_slice(chunk);
        match std::str::from_utf8(&bytes) {
            Ok(_) => {}
            Err(e) if e.error_len().is_none() => self.tail = bytes.split_off(e.valid_up_to()),
            Err(_) => self.broken = true,
        }
    }

    fn valid(&self) -> bool {
        !self.broken && self.tail.is_empty()
    }
}

/// The skeleton as the line's bytes come.
#[derive(Default)]
pub(crate) struct Builder {
    out: Vec<u8>,
    string: Option<Text>,
    values: usize,
    /// The bytes of the strings kept whole.
    kept: usize,
    broken: bool,
    spaced: bool,
}

/// A string being read.
struct Text {
    decoder: StringDecoder,
    /// Its bytes as the line writes them, while it may be kept whole.
    raw: Vec<u8>,
    /// What it decodes to: all of it while it may be kept, else its
    /// first [`PREFIX`] bytes.
    decoded: Vec<u8>,
    /// Once it is to be cut: the digest of what it decodes to, and the
    /// end of what was read, where a marker may start.
    cut: Option<(Running, Vec<u8>)>,
    markers: [bool; COMMAND_OUTPUT.len()],
}

impl Builder {
    pub(crate) fn push(&mut self, mut bytes: &[u8]) {
        while !self.broken && !bytes.is_empty() {
            bytes = if self.string.is_some() {
                self.inside(bytes)
            } else {
                self.outside(bytes)
            };
            self.broken |= self.out.len() > LENGTH || self.values > VALUES;
        }
    }

    /// Takes the bytes outside a string up to the next quote; returns
    /// those past it.
    fn outside<'b>(&mut self, bytes: &'b [u8]) -> &'b [u8] {
        for (i, &byte) in bytes.iter().enumerate() {
            if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
                if !self.spaced {
                    self.out.push(b' ');
                }
                self.spaced = true;
                continue;
            }
            self.spaced = false;
            if byte == b'"' {
                self.string = Some(Text {
                    decoder: StringDecoder::default(),
                    raw: vec![b'"'],
                    decoded: Vec::new(),
                    cut: None,
                    markers: [false; COMMAND_OUTPUT.len()],
                });
                return &bytes[i + 1..];
            }
            self.values += usize::from(matches!(byte, b'{' | b'[' | b',' | b':'));
            self.out.push(byte);
            if self.out.len() > LENGTH || self.values > VALUES {
                self.broken = true;
                break;
            }
        }

        &[]
    }

    /// Takes the bytes of the open string; returns those past its quote.
    fn inside<'b>(&mut self, bytes: &'b [u8]) -> &'b [u8] {
        let Some(text) = &mut self.string else {
            return bytes;
        };
        let bound = if self.kept > BUDGET { PREFIX } else { BOUND };
        // A read at a time, so what is held stays within the bound.
        let taken = &bytes[..bytes.len().min(READ)];
        let before = text.decoded.len();
        let fed = text.decoder.feed(taken, &mut text.decoded);
        let taken = match fed {
            Fed::Closed(n) => n,
            Fed::More => taken.len(),
            Fed::Invalid => {
                self.broken = true;
                return &[];
            }
        };
        text.take(&bytes[..taken], before, bound);
        if matches!(fed, Fed::Closed(_)) {
            self.close();
        }

        &bytes[taken..]
    }

    /// Writes the string that closed.
    fn close(&mut self) {
        let Some(mut text) = self.string.take() else {
            return;
        };
        if text.cut.is_none() && holds(&text.decoded, CUT) {
            text.cut();
        }
        let Some((hash, _)) = text.cut else {
            self.kept += text.decoded.len();
            self.out.extend_from_slice(&text.raw);
            return;
        };
        let start = match std::str::from_utf8(&text.decoded) {
            Ok(start) => start,
            Err(e) => std::str::from_utf8(&text.decoded[..e.valid_up_to()]).unwrap_or_default(),
        };
        let mut cut = format!("{start}{CUT}{}", hash.digest().to_hex());
        for (marker, held) in COMMAND_OUTPUT.iter().zip(text.markers) {
            if held {
                cut.push_str(marker);
            }
        }
        self.out
            .extend_from_slice(Value::String(cut).to_string().as_bytes());
    }

    /// The skeleton; none when the line has none.
    pub(crate) fn finish(mut self) -> Option<String> {
        if self.broken || self.string.is_some() || self.out.len() > LENGTH {
            return None;
        }
        if self.out.last() == Some(&b' ') {
            self.out.pop();
        }
        let text = String::from_utf8(self.out).ok()?;
        serde_json::from_str::<Value>(&text).ok()?;

        Some(text)
    }
}

impl Text {
    /// Takes `raw` bytes of the line, which decoded to what follows
    /// `before`, cutting the string once it is past `bound`.
    fn take(&mut self, raw: &[u8], before: usize, bound: usize) {
        let Some((hash, _)) = &mut self.cut else {
            self.raw.extend_from_slice(raw);
            if self.decoded.len() > bound {
                self.cut();
            }
            return;
        };
        hash.update(&self.decoded[before..]);
        self.mark(before);
        self.decoded.truncate(PREFIX);
    }

    /// Cuts the string, none of which was cut before.
    fn cut(&mut self) {
        self.raw = Vec::new();
        let mut hash = Running::default();
        hash.update(&self.decoded);
        self.cut = Some((hash, Vec::new()));
        self.mark(0);
        self.decoded.truncate(PREFIX);
    }

    /// Looks for each marker in what decoded from `from`, and what came
    /// just before it.
    fn mark(&mut self, from: usize) {
        let Some((_, tail)) = &mut self.cut else {
            return;
        };
        let mut seen = std::mem::take(tail);
        seen.extend_from_slice(&self.decoded[from..]);
        for (marker, held) in COMMAND_OUTPUT.iter().zip(&mut self.markers) {
            *held |= holds(&seen, marker);
        }
        let longest = COMMAND_OUTPUT.iter().map(|m| m.len()).max().unwrap_or(1);
        *tail = seen.split_off(seen.len().saturating_sub(longest - 1));
    }
}

/// Whether `text` stands somewhere in `bytes`.
fn holds(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

/// The text a long line's redacted form, or a stored one, is compared by:
/// its skeleton, which differs where their content does, or, with none,
/// the digest of the whole.
pub(crate) fn comparable(skeleton: &Skeleton) -> String {
    if skeleton.text.is_empty() {
        format!("digest:{}", skeleton.digest)
    } else {
        skeleton.text.clone()
    }
}

#[cfg(test)]
mod tests;
