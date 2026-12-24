//! The payload store (REC-09, §8.1): `payloads/` beside `store.db`,
//! holding the content of each event whose canonical encoding is longer
//! than the payload threshold. A payload's name is HMAC-SHA-256 under
//! the event's commitment key over a fixed label, so without that key no
//! one confirms a guess at the content from it, and two equal contents
//! get two names. The event row keeps a preview, the name and the size;
//! its commitment covers the whole content.
//!
//! Each payload is written to a temporary file in the payload store,
//! synced, renamed into place and the directory synced (REC-09), through
//! a [`Disk`] a test fakes.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io::{self, BufWriter, Cursor, Read, Write};
use std::path::{Path, PathBuf};

use record::commitment::CommitmentKey;
use record::digest::hmac_sha256;
use serde_json::Value;

/// The label every payload name's message is.
const NAME_LABEL: &[u8] = b"parinn payload name v1\0";

/// The most bytes a preview holds (REC-09).
pub const PREVIEW_BYTES: usize = 512;

/// The prefix of a temporary file in the payload store.
const TEMPORARY: &str = ".tmp-";

/// What an event keeps of content it put in the payload store: the
/// payload's name and size, and the content's preview (REC-09).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayloadReference {
    pub name: String,
    /// The payload's length in bytes: its content's canonical encoding.
    pub size: u64,
    pub preview: String,
}

/// The name of the payload of the event whose commitment key is `key`.
#[must_use]
pub fn name(key: &CommitmentKey) -> String {
    hmac_sha256(key.as_bytes(), &[NAME_LABEL]).to_hex()
}

/// The preview of `content`, whose canonical encoding is `canonical`:
/// its `text`, or else that encoding, cut to at most [`PREVIEW_BYTES`]
/// at a character boundary.
#[must_use]
pub fn preview(content: &Value, canonical: &str) -> String {
    let text = content["text"].as_str().unwrap_or(canonical);
    let mut end = text.len().min(PREVIEW_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }

    text[..end].to_owned()
}

/// Writes a payload's bytes to the file it is given.
pub type Fill<'f> = dyn FnMut(&mut dyn Write) -> io::Result<()> + 'f;

/// The file operations the payload store makes.
pub trait Disk: Send {
    /// Writes `bytes` to a new or truncated file at `path`, readable
    /// only by its owner, and syncs it.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be written or synced.
    fn write_synced(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;

    /// [`Self::write_synced`] of what `fill` writes, so a payload is
    /// never held whole (SEC-05). A disk that overrides it not holds it.
    ///
    /// # Errors
    ///
    /// Fails when `fill` does, or the file cannot be written or synced.
    fn write_synced_with(&self, path: &Path, fill: &mut Fill<'_>) -> io::Result<()> {
        let mut bytes = Vec::new();
        fill(&mut bytes)?;
        self.write_synced(path, &bytes)
    }

    /// The file at `path`, to read a piece at a time.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be opened.
    fn open(&self, path: &Path) -> io::Result<Box<dyn Read>> {
        Ok(Box::new(Cursor::new(self.read(path)?)))
    }

    /// Renames `from` to `to`, replacing it.
    ///
    /// # Errors
    ///
    /// Fails when the rename does.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;

    /// Syncs the directory `dir`, so a rename in it lasts.
    ///
    /// # Errors
    ///
    /// Fails when the directory cannot be opened or synced.
    fn sync_dir(&self, dir: &Path) -> io::Result<()>;

    /// The bytes of the file at `path`.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be read.
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;

    /// Removes the file at `path` and syncs the directory it lay in; a
    /// file that is not there is already removed.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be removed or the directory synced.
    fn remove(&self, path: &Path) -> io::Result<()>;
}

/// The file system.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsDisk;

impl Disk for OsDisk {
    fn write_synced(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.write_synced_with(path, &mut |file| file.write_all(bytes))
    }

    fn write_synced_with(&self, path: &Path, fill: &mut Fill<'_>) -> io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = BufWriter::new(options.open(path)?);
        fill(&mut file)?;
        file.into_inner()?.sync_all()
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read>> {
        Ok(Box::new(fs::File::open(path)?))
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        // A directory opens for reading on Unix, and syncs; elsewhere
        // the rename alone is what the platform offers.
        #[cfg(unix)]
        fs::File::open(dir)?.sync_all()?;
        #[cfg(not(unix))]
        let _ = dir;

        Ok(())
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        }

        self.sync_dir(path.parent().unwrap_or_else(|| Path::new(".")))
    }
}

/// The payload store at one directory.
pub struct Payloads {
    dir: PathBuf,
    pub(crate) disk: Box<dyn Disk>,
}

impl fmt::Debug for Payloads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Payloads").field("dir", &self.dir).finish()
    }
}

impl Payloads {
    /// The payload store at `dir`, written through `disk`.
    #[must_use]
    pub fn new(dir: PathBuf, disk: Box<dyn Disk>) -> Self {
        Self { dir, disk }
    }

    /// Writes `bytes` as the payload `name`: to a temporary file in the
    /// payload store, synced, then renamed into place, the directory
    /// synced after. The payload store is made, readable only by its
    /// owner, when it does not exist.
    ///
    /// # Errors
    ///
    /// Fails when the payload store cannot be made, or a step fails.
    pub fn write(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.put(name, &mut |temporary| {
            self.disk.write_synced(temporary, bytes)
        })
    }

    /// [`Self::write`] of what `fill` writes.
    ///
    /// # Errors
    ///
    /// As `write`, and fails when `fill` does.
    pub fn write_with(&self, name: &str, fill: &mut Fill<'_>) -> io::Result<()> {
        self.put(name, &mut |temporary| {
            self.disk.write_synced_with(temporary, fill)
        })
    }

    /// Writes the payload `name` as `write` writes the temporary file,
    /// which is removed when that fails, for no purge finds one; when it
    /// cannot be removed either, the error says that it stays.
    fn put(&self, name: &str, write: &mut dyn FnMut(&Path) -> io::Result<()>) -> io::Result<()> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&self.dir)?;
        let temporary = self.dir.join(format!("{TEMPORARY}{name}"));
        if let Err(failed) = write(&temporary) {
            return Err(match self.disk.remove(&temporary) {
                Ok(()) => failed,
                Err(stays) => io::Error::new(
                    failed.kind(),
                    format!("{failed}; its temporary file stays: {stays}"),
                ),
            });
        }
        self.disk.rename(&temporary, &self.dir.join(name))?;

        self.disk.sync_dir(&self.dir)
    }

    /// The bytes of the payload `name`.
    ///
    /// # Errors
    ///
    /// Fails when `name` is no payload name, or the payload cannot be
    /// read.
    pub fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        self.disk.read(&self.path_of(name)?)
    }

    /// The payload `name`, to read a piece at a time.
    ///
    /// # Errors
    ///
    /// Fails when `name` is no payload name, or the payload cannot be
    /// opened.
    pub fn open(&self, name: &str) -> io::Result<Box<dyn Read>> {
        self.disk.open(&self.path_of(name)?)
    }

    /// The name of each payload held, in no order; none when the payload
    /// store does not exist. A temporary file is no payload.
    ///
    /// # Errors
    ///
    /// Fails when the payload store cannot be listed.
    pub fn names(&self) -> io::Result<Vec<String>> {
        let mut files = self.files()?;
        files.retain(|name| is_name(name));

        Ok(files)
    }

    /// The name of each payload there is a file of, whole or the
    /// temporary one a crash left.
    ///
    /// # Errors
    ///
    /// As [`names`](Self::names).
    pub fn names_with_temporary(&self) -> io::Result<BTreeSet<String>> {
        let files = self.files()?.into_iter();
        let named = files.map(|f| f.strip_prefix(TEMPORARY).map(str::to_owned).unwrap_or(f));

        Ok(named.filter(|name| is_name(name)).collect())
    }

    /// The name of each file in the payload store that is text; none
    /// when the payload store does not exist.
    fn files(&self) -> io::Result<Vec<String>> {
        let listing = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            listing => listing?,
        };
        let mut files = Vec::new();
        for item in listing {
            files.extend(item?.file_name().into_string().ok());
        }

        Ok(files)
    }

    /// Removes the payload `name`, and a temporary file a crash left for
    /// it; a payload that is not there is already removed (ADM-07).
    ///
    /// # Errors
    ///
    /// Fails when `name` is no payload name, or a file cannot be removed.
    pub fn remove(&self, name: &str) -> io::Result<()> {
        self.disk
            .remove(&self.dir.join(format!("{TEMPORARY}{name}")))?;

        self.disk.remove(&self.path_of(name)?)
    }

    /// The path of the payload `name`, which must be one.
    fn path_of(&self, name: &str) -> io::Result<PathBuf> {
        if !is_name(name) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "no payload name",
            ));
        }

        Ok(self.dir.join(name))
    }
}

/// Whether `name` is a payload's: 64 lowercase hexadecimal digits.
pub(crate) fn is_name(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests;
