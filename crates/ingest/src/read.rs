//! Reading a transcript source: the file at a resolved path, opened
//! without blocking on a FIFO and refused unless it is the regular file
//! the path resolved to (SEC-18), then split into the lines ingest may
//! consume, each with the byte offsets it spans (REC-03). Ingest reads it
//! in [`Windows`] of whole lines, so it holds at most [`WINDOW_BYTES`] of
//! a source at a time, or the one line that is longer (I1).

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Take};
use std::path::Path;

use record::digest::Digest;
use store::source::{Span, Zeroed};

/// The most bytes of a source ingest holds at a time, but for one line
/// longer than this, which is read whole and recorded (I1).
pub const WINDOW_BYTES: usize = 64 << 20;

/// How many bytes of a source one read asks the file system for.
const BUFFER_BYTES: usize = 1 << 20;

/// Some consecutive whole lines of a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    /// The byte offset it starts at.
    pub offset: u64,
    pub bytes: Vec<u8>,
}

/// A reader's bytes cut into [`Window`]s at line ends: each holds as many
/// whole lines as fit in `limit` bytes, and at least one, so a limit of 0
/// gives a line at a time. A last line without its newline is one too.
/// They end where the reader first did: bytes a source gains after that
/// are a later ingest's, so two reads of the same bytes cut them alike.
pub struct Windows<R> {
    reader: R,
    limit: usize,
    offset: u64,
    /// The line read that did not fit the window before it.
    next: Vec<u8>,
    /// Whether the reader found its end.
    ended: bool,
}

impl<R: BufRead> Windows<R> {
    /// The windows of `reader`, whose first byte is at `offset`.
    pub fn new(reader: R, offset: u64, limit: usize) -> Self {
        Self {
            reader,
            limit,
            offset,
            next: Vec::new(),
            ended: false,
        }
    }

    /// Reads the next line onto `line`; nothing once the reader has ended.
    fn line(&mut self, line: &mut Vec<u8>) -> io::Result<()> {
        if !self.ended {
            let read = self.reader.read_until(b'\n', line)?;
            self.ended = read == 0 || !line.ends_with(b"\n");
        }

        Ok(())
    }

    /// The next window; none at the end.
    fn window(&mut self) -> io::Result<Option<Window>> {
        let mut bytes = std::mem::take(&mut self.next);
        if bytes.is_empty() {
            self.line(&mut bytes)?;
        }
        while !bytes.is_empty() && bytes.len() < self.limit {
            let mut line = Vec::new();
            self.line(&mut line)?;
            if line.is_empty() {
                break;
            }
            if bytes.len() + line.len() > self.limit {
                self.next = line;
                break;
            }
            bytes.append(&mut line);
        }
        if bytes.is_empty() {
            return Ok(None);
        }
        let offset = self.offset;
        self.offset += bytes.len() as u64;

        Ok(Some(Window { offset, bytes }))
    }
}

impl<R: BufRead> Iterator for Windows<R> {
    type Item = io::Result<Window>;

    fn next(&mut self) -> Option<Self::Item> {
        self.window().transpose()
    }
}

/// The windows of the transcript at `path`, opened as [`regular_file`]
/// opens it, from the byte `from` up to the byte `to`.
///
/// # Errors
///
/// Fails when the file cannot be opened or sought.
pub fn windows(
    path: &Path,
    from: u64,
    to: u64,
    limit: usize,
) -> io::Result<Windows<BufReader<Take<File>>>> {
    let mut file = regular_file(path)?;
    file.seek(SeekFrom::Start(from))?;

    Ok(Windows::new(
        BufReader::with_capacity(BUFFER_BYTES, file.take(to.saturating_sub(from))),
        from,
        limit,
    ))
}

/// How many bytes of the transcript at `path` its complete lines take: up
/// to the last line break, and no further than the end of line `limit`
/// when given.
///
/// # Errors
///
/// Fails when the file cannot be opened or read.
pub fn complete_end(path: &Path, limit: Option<usize>) -> io::Result<u64> {
    complete_end_of(
        BufReader::with_capacity(BUFFER_BYTES, regular_file(path)?),
        limit,
    )
}

/// [`complete_end`] of `reader`'s bytes.
fn complete_end_of(mut reader: impl BufRead, limit: Option<usize>) -> io::Result<u64> {
    let (mut read, mut end, mut lines) = (0u64, 0u64, 0usize);
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(end);
        }
        for (i, _) in chunk.iter().enumerate().filter(|(_, b)| **b == b'\n') {
            if limit.is_some_and(|n| lines >= n) {
                return Ok(end);
            }
            lines += 1;
            end = read + i as u64 + 1;
        }
        let taken = chunk.len();
        read += taken as u64;
        reader.consume(taken);
    }
}

/// The consumed-prefix hash of the first `offset` bytes of the transcript
/// at `path`, `spans` zeroed (SEC-31, REC-07); none when it holds fewer.
///
/// # Errors
///
/// Fails when the file cannot be opened or read.
pub fn prefix_digest(path: &Path, offset: u64, spans: &[Span]) -> io::Result<Option<Digest>> {
    let mut reader = BufReader::with_capacity(BUFFER_BYTES, regular_file(path)?.take(offset));
    let mut hash = Zeroed::new(spans);
    let mut read = 0u64;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok((read == offset).then(|| hash.digest()));
        }
        hash.update(chunk);
        let taken = chunk.len();
        read += taken as u64;
        reader.consume(taken);
    }
}

/// One line ingest may consume: its text without the newline, and the
/// bytes it spans with the newline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line<'a> {
    pub text: &'a str,
    /// The byte offset it starts at.
    pub offset: u64,
    /// The byte offset just past it and its newline.
    pub end: u64,
}

/// The bytes of the transcript at `path`, a path already resolved
/// within the allowed roots. It is opened only when it is a regular
/// file, without blocking should it become a FIFO, and read only when
/// the file opened is the one looked at: a link or other file swapped in
/// between is refused.
///
/// # Errors
///
/// Fails when the path is not a regular file, cannot be opened or read,
/// or changed between the look and the open.
pub fn transcript(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = regular_file(path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;

    Ok(bytes)
}

/// The regular file at `path`, opened for reading: refused unless it is
/// a regular file, opened without blocking should it become a FIFO, and
/// refused unless the file opened is the one looked at, so a link or
/// other file swapped in between is refused, not followed (SEC-18,
/// ENG-03). Ingest reads transcripts through it, and `parinn verify`
/// and the start markers' readers read through it too.
///
/// # Errors
///
/// Fails when the path is not a regular file, cannot be opened, or
/// changed between the look and the open.
pub fn regular_file(path: &Path) -> io::Result<File> {
    let looked = fs::symlink_metadata(path)?;
    if !looked.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    let file = open(path)?;
    same_file(&looked, &file.metadata()?)?;

    Ok(file)
}

/// Opens `path` for reading, never waiting for a FIFO's writer.
fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(NONBLOCK);
    }
    options.open(path)
}

/// `O_NONBLOCK` where this parinn knows it; an open with it never waits
/// for a FIFO's writer.
#[cfg(any(target_os = "linux", target_os = "android"))]
const NONBLOCK: i32 = 0o4000;
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd"
))]
const NONBLOCK: i32 = 0x0004;
#[cfg(all(
    unix,
    not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd"
    ))
))]
const NONBLOCK: i32 = 0;

/// Refuses `opened` unless it is the regular file `looked` described.
fn same_file(looked: &fs::Metadata, opened: &fs::Metadata) -> io::Result<()> {
    #[cfg(unix)]
    let same = {
        use std::os::unix::fs::MetadataExt;
        looked.dev() == opened.dev() && looked.ino() == opened.ino()
    };
    #[cfg(not(unix))]
    let same = looked.len() == opened.len();
    if opened.is_file() && same {
        return Ok(());
    }

    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "the file changed while it was opened",
    ))
}

/// The lines of `text` ingest may consume, in order: each ended by a
/// newline, and a last one without its newline only when it parses as
/// JSON, as the harness may still be writing it.
#[must_use]
pub fn lines(text: &str) -> Vec<Line<'_>> {
    lines_at(text, 0)
}

/// [`lines`] of `text`, a window whose first byte is at `base`.
#[must_use]
pub fn lines_at(text: &str, base: u64) -> Vec<Line<'_>> {
    let mut out = Vec::new();
    let mut offset = 0;
    for piece in text.split_inclusive('\n') {
        let end = offset + piece.len();
        let line = piece.strip_suffix('\n');
        let consumable = line.or_else(|| {
            serde_json::from_str::<serde_json::Value>(piece)
                .is_ok()
                .then_some(piece)
        });
        match consumable {
            Some(text) => out.push(Line {
                text,
                offset: base + offset as u64,
                end: base + end as u64,
            }),
            None => break,
        }
        offset = end;
    }

    out
}

#[cfg(test)]
mod tests;
