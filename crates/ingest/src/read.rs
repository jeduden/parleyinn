//! Reading a transcript source: the file at a resolved path, opened
//! without blocking on a FIFO and refused unless it is the regular file
//! the path resolved to (SEC-18), then split into the lines ingest may
//! consume, each with the byte offsets it spans (REC-03). Ingest reads it
//! in [`Windows`] of whole lines, so of a source it holds at most a window
//! and the line that did not fit in it, each [`WINDOW_BYTES`] at most. A
//! longer line comes as the [`Long`] range it spans, read a chunk at a time
//! by each pass (SEC-05).

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Take};
use std::path::Path;

use record::digest::{Digest, Running};
use store::source::{Span, Zeroed};

use crate::IngestError;
use crate::skeleton::Skeleton;

/// The most bytes of a source one window holds: a line longer than this is
/// never held whole (SEC-05).
pub const WINDOW_BYTES: usize = 8 << 20;

/// How many bytes of a source one read asks the file system for.
const BUFFER_BYTES: usize = 1 << 20;

/// Some consecutive whole lines of a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    /// The byte offset it starts at.
    pub offset: u64,
    pub bytes: Vec<u8>,
}

/// A line longer than a window: the range of the source it spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Long {
    /// The byte offset it starts at.
    pub offset: u64,
    /// How many bytes it takes, its newline included.
    pub length: u64,
    /// The digest of those bytes.
    pub digest: Digest,
    /// Whether it ends in a newline.
    pub terminated: bool,
}

impl Long {
    /// How many bytes its text takes, without the newline.
    #[must_use]
    pub fn text_length(&self) -> u64 {
        self.length - u64::from(self.terminated)
    }
}

/// What a source is read as, a piece at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Lines(Window),
    Long(Long),
}

/// A line read that the window before it did not take.
enum Next {
    Held(Vec<u8>),
    Long {
        length: u64,
        digest: Digest,
        terminated: bool,
    },
}

/// A reader's bytes cut into [`Piece`]s at line ends: each window holds
/// as many whole lines as fit in `limit` bytes, and at least one, so a
/// limit of 0 gives a line at a time; a line longer than the limit, or,
/// for a limit of 0, than [`WINDOW_BYTES`], is a [`Long`] piece of its
/// own. A last line without its newline is one too. They end where the
/// reader first did: bytes a source gains after that are a later
/// ingest's, so two reads of the same bytes cut them alike.
pub struct Windows<R> {
    reader: R,
    limit: usize,
    offset: u64,
    /// The line read that did not fit the window before it.
    next: Option<Next>,
    /// Whether the reader found its end.
    ended: bool,
}

impl<R: BufRead> Windows<R> {
    /// The pieces of `reader`, whose first byte is at `offset`.
    pub fn new(reader: R, offset: u64, limit: usize) -> Self {
        Self {
            reader,
            limit,
            offset,
            next: None,
            ended: false,
        }
    }

    /// The longest line a window holds.
    fn longest(&self) -> usize {
        if self.limit == 0 {
            WINDOW_BYTES
        } else {
            self.limit
        }
    }

    /// Reads the next line; none once the reader has ended.
    fn line(&mut self) -> io::Result<Option<Next>> {
        let mut line = Vec::new();
        let longest = self.longest();
        while !self.ended {
            let chunk = self.reader.fill_buf()?;
            if chunk.is_empty() {
                self.ended = true;
                break;
            }
            let newline = chunk.iter().position(|&b| b == b'\n');
            let taken = newline.map_or(chunk.len(), |i| i + 1);
            if line.len() + taken > longest {
                return self.long(&line).map(Some);
            }
            line.extend_from_slice(&chunk[..taken]);
            self.reader.consume(taken);
            if newline.is_some() {
                return Ok(Some(Next::Held(line)));
            }
        }

        Ok((!line.is_empty()).then_some(Next::Held(line)))
    }

    /// The rest of a line too long to hold, which starts with `begun`,
    /// passed by and hashed.
    fn long(&mut self, begun: &[u8]) -> io::Result<Next> {
        let mut hash = Running::default();
        hash.update(begun);
        let mut length = begun.len() as u64;
        let mut terminated = false;
        while !terminated {
            let chunk = self.reader.fill_buf()?;
            if chunk.is_empty() {
                self.ended = true;
                break;
            }
            let newline = chunk.iter().position(|&b| b == b'\n');
            let taken = newline.map_or(chunk.len(), |i| i + 1);
            hash.update(&chunk[..taken]);
            length += taken as u64;
            terminated = newline.is_some();
            self.reader.consume(taken);
        }

        Ok(Next::Long {
            length,
            digest: hash.digest(),
            terminated,
        })
    }

    /// The next piece; none at the end.
    fn piece(&mut self) -> io::Result<Option<Piece>> {
        let first = match self.next.take() {
            Some(next) => Some(next),
            None => self.line()?,
        };
        let offset = self.offset;
        let mut bytes = match first {
            None => return Ok(None),
            Some(Next::Long {
                length,
                digest,
                terminated,
            }) => {
                self.offset += length;
                return Ok(Some(Piece::Long(Long {
                    offset,
                    length,
                    digest,
                    terminated,
                })));
            }
            Some(Next::Held(bytes)) => bytes,
        };
        while bytes.len() < self.limit {
            match self.line()? {
                Some(Next::Held(mut line)) if bytes.len() + line.len() <= self.limit => {
                    bytes.append(&mut line);
                }
                next => {
                    self.next = next;
                    break;
                }
            }
        }
        self.offset += bytes.len() as u64;

        Ok(Some(Piece::Lines(Window { offset, bytes })))
    }
}

impl<R: BufRead> Iterator for Windows<R> {
    type Item = io::Result<Piece>;

    fn next(&mut self) -> Option<Self::Item> {
        self.piece().transpose()
    }
}

/// The bytes of one range of a transcript, its first at offset 0, read
/// and sought as a file of its own.
pub struct Range {
    file: File,
    start: u64,
    length: u64,
    at: u64,
}

/// The `length` bytes from `start` of the transcript at `path`, opened
/// as [`regular_file`] opens it.
///
/// # Errors
///
/// Fails when the file cannot be opened or sought.
pub fn range(path: &Path, start: u64, length: u64) -> io::Result<Range> {
    let mut file = regular_file(path)?;
    file.seek(SeekFrom::Start(start))?;

    Ok(Range {
        file,
        start,
        length,
        at: 0,
    })
}

impl Read for Range {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.length.saturating_sub(self.at);
        let most = usize::try_from(left).map_or(buf.len(), |l| l.min(buf.len()));
        let n = self.file.read(&mut buf[..most])?;
        self.at += n as u64;

        Ok(n)
    }
}

impl Seek for Range {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.length.checked_add_signed(by),
        }
        .and_then(|at| Some((at, self.start.checked_add(at)?)));
        let (at, in_file) = at.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        self.file.seek(SeekFrom::Start(in_file))?;
        self.at = at;

        Ok(at)
    }
}

/// Hands `take` each line of the transcript at `path` between the bytes
/// `from` and `to`, a line at a time: a line too long to hold as its
/// [`Skeleton`], empty when it has none, with the byte offset just past
/// it, until `take` answers that it wants no more. Returns how many of
/// the long lines handed over had none, for a caller that reads their
/// structure to count (I6).
///
/// # Errors
///
/// Fails when the file cannot be opened or read.
pub fn each_line(
    path: &Path,
    from: u64,
    to: u64,
    take: &mut dyn FnMut(&str, u64) -> bool,
) -> io::Result<u64> {
    let mut unread = 0;
    for piece in windows(path, from, to, 0)? {
        let more = match piece? {
            Piece::Lines(window) => {
                let end = window.offset + window.bytes.len() as u64;
                take(&String::from_utf8_lossy(&window.bytes), end)
            }
            Piece::Long(long) => {
                let skeleton = Skeleton::of(path, &long)?;
                unread += u64::from(skeleton.text.is_empty());
                take(&skeleton.text, long.offset + long.length)
            }
        };
        if !more {
            break;
        }
    }

    Ok(unread)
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
    let mut file = regular_file(path)?;
    // With no line to stop at, the last line break is looked for from
    // the end, so a poll reads only the tail of what it has seen.
    match limit {
        None => last_break(&mut file),
        Some(_) => complete_end_of(BufReader::with_capacity(BUFFER_BYTES, file), limit),
    }
}

/// The offset just past the last line break `source` holds, 0 with
/// none, read back from its end.
fn last_break(source: &mut (impl Read + Seek)) -> io::Result<u64> {
    let mut end = source.seek(SeekFrom::End(0))?;
    let mut buffer = vec![0; BUFFER_BYTES];
    while end > 0 {
        let size = usize::try_from(end).map_or(BUFFER_BYTES, |e| e.min(BUFFER_BYTES));
        let start = end - size as u64;
        source.seek(SeekFrom::Start(start))?;
        source.read_exact(&mut buffer[..size])?;
        if let Some(at) = buffer[..size].iter().rposition(|&b| b == b'\n') {
            return Ok(start + at as u64 + 1);
        }
        end = start;
    }

    Ok(0)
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
/// Fails when the file cannot be opened or read, or the deadline has
/// `passed`, which is looked at before each buffer read.
pub(crate) fn prefix_digest(
    path: &Path,
    offset: u64,
    spans: &[Span],
    passed: &dyn Fn() -> bool,
) -> Result<Option<Digest>, IngestError> {
    let mut hash = Zeroed::new(spans);
    let mut cut = false;
    let read = prefix(path, offset, &mut |bytes| {
        cut = passed();
        if !cut {
            hash.update(bytes);
        }
        !cut
    });
    let read = read.map_err(|source| IngestError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    if cut {
        return Err(IngestError::DeadlinePassed);
    }

    Ok((read == offset).then(|| hash.digest()))
}

/// The consumed-prefix hash [`prefix_digest`] gives, once per set of
/// `spans`, the transcript read once, a buffer at a time: how a purge
/// reads it ([`store::source::Transcripts`]).
///
/// # Errors
///
/// Fails when the file cannot be opened or read.
pub fn prefix_digests<const N: usize>(
    path: &Path,
    offset: u64,
    spans: [&[Span]; N],
) -> io::Result<Option<[Digest; N]>> {
    let mut hashes = spans.map(Zeroed::new);
    let read = prefix(path, offset, &mut |bytes| {
        for hash in &mut hashes {
            hash.update(bytes);
        }
        true
    })?;

    Ok((read == offset).then(|| hashes.map(|h| h.digest())))
}

/// Hands the first `offset` bytes of the transcript at `path` to `take`,
/// a buffer at a time, until it answers that it wants no more; how many
/// bytes it read.
fn prefix(path: &Path, offset: u64, take: &mut dyn FnMut(&[u8]) -> bool) -> io::Result<u64> {
    let mut reader = BufReader::with_capacity(BUFFER_BYTES, regular_file(path)?.take(offset));
    let mut read = 0u64;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() || !take(chunk) {
            return Ok(read);
        }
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
    /// The range of a line too long to hold, whose `text` is then its
    /// skeleton.
    pub long: Option<Long>,
}

/// The regular file at `path`, a path already resolved within the
/// allowed roots, opened for reading: refused unless it is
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
                long: None,
            }),
            None => break,
        }
        offset = end;
    }

    out
}

#[cfg(test)]
mod tests;
