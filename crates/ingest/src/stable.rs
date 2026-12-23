//! A transcript line's bytes read more than once (SEC-05, SEC-08): the
//! redaction of a long line goes back over what it scanned, to copy a
//! string no rule matched, and a transcript rewritten between the two
//! reads would put bytes no rule saw into the record. So every read
//! gives the bytes the first one gave, a block at a time, or fails; and
//! the first reads, all of them, are the line the survey read.

use std::io::{self, Read, Seek, SeekFrom};

use record::digest::{Digest, Running};

/// How many bytes are read, and known again, at a time.
const BLOCK: usize = 64 << 10;

/// A line's bytes, the same however often they are read.
pub(crate) struct Stable<R> {
    inner: R,
    length: u64,
    at: u64,
    /// The block held, and which it is.
    block: Vec<u8>,
    held: Option<usize>,
    /// The digest of each block as it was first read, in order.
    seen: Vec<Digest>,
    /// Every first read, one after the other.
    line: Running,
    changed: bool,
}

impl<R: Read + Seek> Stable<R> {
    /// The `length` bytes of `inner`.
    pub(crate) fn new(inner: R, length: u64) -> Self {
        Self {
            inner,
            length,
            at: 0,
            block: Vec::new(),
            held: None,
            seen: Vec::new(),
            line: Running::default(),
            changed: false,
        }
    }

    /// Whether a read found other bytes than were there before.
    pub(crate) fn changed(&self) -> bool {
        self.changed
    }

    /// Whether the line was read whole, and, with its newline when
    /// `terminated`, is the line `digest` names.
    pub(crate) fn is(&self, terminated: bool, digest: Digest) -> bool {
        let mut line = self.line.clone();
        if terminated {
            line.update(b"\n");
        }

        !self.changed
            && self.seen.len() as u64 == self.length.div_ceil(BLOCK as u64)
            && line.digest() == digest
    }

    /// Holds the block `index`: the next one first read, or one read
    /// before, which is refused unless it is what it was.
    fn load(&mut self, index: usize) -> io::Result<()> {
        if self.held == Some(index) {
            return Ok(());
        }
        // Every block before it is read first, so the line's digest
        // takes them in order.
        while self.seen.len() < index {
            self.load(self.seen.len())?;
        }
        self.held = None;
        let start = index as u64 * BLOCK as u64;
        let size = self.length.saturating_sub(start).min(BLOCK as u64);
        self.block.clear();
        self.inner.seek(SeekFrom::Start(start))?;
        (&mut self.inner).take(size).read_to_end(&mut self.block)?;
        let digest = Digest::of(&[&self.block]);
        let same = self.seen.get(index).is_none_or(|seen| *seen == digest);
        if !same || self.block.len() as u64 != size {
            self.changed = true;
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the line changed while it was read",
            ));
        }
        if index == self.seen.len() {
            self.seen.push(digest);
            self.line.update(&self.block);
        }
        self.held = Some(index);

        Ok(())
    }
}

impl<R: Read + Seek> Read for Stable<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.length {
            return Ok(0);
        }
        let index = usize::try_from(self.at / BLOCK as u64)
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        self.load(index)?;
        let from = usize::try_from(self.at % BLOCK as u64).unwrap_or(BLOCK);
        let n = self.block.len().saturating_sub(from).min(buf.len());
        buf[..n].copy_from_slice(&self.block[from..from + n]);
        self.at += n as u64;

        Ok(n)
    }
}

impl<R: Read + Seek> Seek for Stable<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.length.checked_add_signed(by),
        }
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;

        Ok(self.at)
    }
}

#[cfg(test)]
mod tests;
