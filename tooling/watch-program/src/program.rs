//! What the kernel opens to start a program and no system call shows:
//! a script's interpreter and an ELF program's loader.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::OpenOptionsExt;

/// What a program's own bytes name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Needs {
    Interpreter(String),
    Loader(String),
    Nothing,
}

/// The longest interpreter or loader name read.
const LONGEST: usize = 4096;

/// Linux's flag that keeps an open of a pipe from waiting for a writer.
const NONBLOCKING: i32 = 0o4000;

/// Opens `path` if it leads to a file: reading a pipe may never end. What
/// was opened is what is looked at, so the name cannot change between.
pub fn open_file(path: &str) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(NONBLOCKING)
        .open(path)?;
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(io::Error::other("not a file"))
    }
}

/// Reads what the program at `path` needs to start.
pub fn needs(path: &str) -> io::Result<Needs> {
    let mut file = open_file(path)?;
    let mut head = [0; 64];
    let read = file.read(&mut head)?;
    let head = &head[..read];
    if head.starts_with(b"#!") {
        file.seek(SeekFrom::Start(2))?;
        return interpreter(&mut file);
    }
    if head.starts_with(b"\x7fELF") {
        return loader(&mut file, head);
    }
    Ok(Needs::Nothing)
}

fn unreadable(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

/// The first word of a `#!` line.
fn interpreter(file: &mut impl Read) -> io::Result<Needs> {
    let mut line = Vec::new();
    file.take(LONGEST as u64).read_to_end(&mut line)?;
    let line = line.split(|&b| b == b'\n').next().unwrap_or_default();
    let line = std::str::from_utf8(line).map_err(|_| unreadable("#! line is not text"))?;
    let word = line.split_whitespace().next();
    let word = word.ok_or_else(|| unreadable("#! line names no interpreter"))?;
    Ok(Needs::Interpreter(word.to_owned()))
}

/// The little-endian number of `len` bytes at `at`.
fn number(bytes: &[u8], at: usize, len: usize) -> io::Result<u64> {
    let field = bytes
        .get(at..at + len)
        .ok_or_else(|| unreadable("short ELF file"))?;
    Ok(field.iter().rev().fold(0, |n, &b| (n << 8) | u64::from(b)))
}

/// The `PT_INTERP` segment's name, of a 32 or 64 bit ELF file.
fn loader(file: &mut (impl Read + Seek), head: &[u8]) -> io::Result<Needs> {
    const PT_INTERP: u64 = 3;
    let wide = number(head, 4, 1)? == 2;
    if number(head, 5, 1)? != 1 {
        return Err(unreadable("big-endian ELF file"));
    }
    // Where the header keeps the program headers, and where each of
    // those keeps its offset and size.
    let (table, table_len, entry_at, count_at, offset_at, size_at, word) = if wide {
        (32, 8, 54, 56, 8, 32, 8)
    } else {
        (28, 4, 42, 44, 4, 16, 4)
    };
    let table = number(head, table, table_len)?;
    let entry = number(head, entry_at, 2)?;
    for index in 0..number(head, count_at, 2)? {
        file.seek(SeekFrom::Start(table.saturating_add(index * entry)))?;
        let mut header = [0; 56];
        let read = file.read(&mut header)?;
        let header = &header[..read];
        if number(header, 0, 4)? != PT_INTERP {
            continue;
        }
        let size = number(header, size_at, word)?;
        file.seek(SeekFrom::Start(number(header, offset_at, word)?))?;
        let mut name = Vec::new();
        if size > LONGEST as u64 {
            return Err(unreadable("loader name too long"));
        }
        file.take(size).read_to_end(&mut name)?;
        if (name.len() as u64) < size {
            return Err(unreadable("short ELF file"));
        }
        let name = name.split(|&b| b == 0).next().unwrap_or_default();
        let name = std::str::from_utf8(name).map_err(|_| unreadable("loader name"))?;
        return Ok(Needs::Loader(name.to_owned()));
    }
    Ok(Needs::Nothing)
}

#[cfg(test)]
pub(crate) mod tests;
