//! The log's files (OPS-02): `audit-NNNNNN.jsonl` in the log's
//! directory, numbered from 1, each `0600` and one entry per line. The
//! chain runs across files: once a file reaches [`ROTATE_AT`] bytes the
//! next entry starts the next file, chained to the last entry of the
//! one before. Appends take the directory's `lock` file, waiting for it
//! with a deadline (ENG-03), so processes appending at once each
//! chain to the entry before.
//!
//! An entry is in the log once its line break is. What an append cut
//! short leaves after a file's last line break is an unfinished entry:
//! no written byte is ever changed or removed, so it stays, the log
//! continues in its next file, and the first entry there notes its
//! length and hash.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, TryLockError};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use record::digest::Digest;

use crate::AuditError;
use crate::entry::{Entry, Occurrence, UnfinishedEntry};

/// The size at which a file rotates: the entry after it starts the
/// next file.
pub const ROTATE_AT: u64 = 1 << 20;

/// What starts and ends a file's name around its number.
const PREFIX: &str = "audit-";
const SUFFIX: &str = ".jsonl";

/// Why a file that holds nothing breaks the log anywhere but at its end.
const EMPTY: &str = "empty but not the last file";

/// The file appends lock.
const LOCK: &str = "lock";

/// How often an append tries the lock, and how long it waits between
/// tries: about 40 ms in all, inside the shortest hook budget's
/// share (NFR-02).
const LOCK_ATTEMPTS: u32 = 40;
const LOCK_PAUSE: Duration = Duration::from_millis(1);

/// How many entries go under one lock at most: few enough that another
/// append gets the lock well inside its deadline.
const AT_ONCE: usize = 256;

/// What a check of the whole log found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checked {
    pub files: usize,
    pub entries: u64,
}

/// What the log holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contents {
    pub files: usize,
    /// Every entry, in order.
    pub entries: Vec<Entry>,
    /// The unfinished entries at the log's end, oldest first, that no
    /// entry notes yet: the next one appended does.
    pub unfinished: Vec<UnfinishedEntry>,
}

/// What one file of the log holds.
struct Text {
    /// Its whole lines.
    whole: String,
    /// The bytes after its last line break.
    rest: Vec<u8>,
}

impl Text {
    fn is_empty(&self) -> bool {
        self.whole.is_empty() && self.rest.is_empty()
    }
}

/// Where the next entry goes.
struct Tail {
    /// The number of its file.
    file: u32,
    /// The entry it chains to.
    last: Option<Entry>,
    /// The unfinished entries after `last`, oldest first.
    unfinished: Vec<UnfinishedEntry>,
    /// The files from the one `last` is in up to `file`, which must be on
    /// disk before `file` is: a power cut that shortened one would break
    /// the chain for good.
    before: Vec<u32>,
}

/// How far the log reached at one moment, each file's number and length:
/// what [`Log::copy_to`] copies of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extent(Vec<(u32, u64)>);

/// The audit log in its directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Log {
    dir: PathBuf,
}

impl Log {
    /// The log in `dir`, which need not exist yet.
    #[must_use]
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Its directory.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The path of the log's file numbered `n`.
    #[must_use]
    pub fn file(&self, n: u32) -> PathBuf {
        self.dir.join(name(n))
    }

    /// Appends the entry reporting `occurrence` at `time`, chained to
    /// the log's last entry, making the directory `0700` and the file
    /// `0600` where they do not exist yet.
    ///
    /// # Errors
    ///
    /// Fails when the lock stays held past its deadline, when a file
    /// cannot be read or written, or when the last line does not parse,
    /// so nothing could chain to it.
    pub fn append(&self, occurrence: &Occurrence, time: u64) -> Result<Entry, AuditError> {
        owner_only_dir()
            .create(&self.dir)
            .map_err(failed(&self.dir))?;
        let lock = self.lock()?;
        let (entry, _) = self.add(occurrence, time)?;
        drop(lock);

        Ok(entry)
    }

    /// Appends the entry reporting each of `occurrences`, in order, as
    /// [`append`](Self::append) does, reading the log's end once for
    /// every [`AT_ONCE`] of them, so that what one ingest or purge found
    /// of many lines costs no read each. Another process may append
    /// between two such groups. For none it makes and reads nothing.
    ///
    /// # Errors
    ///
    /// As [`append`](Self::append): the group that failed and those after
    /// it are not in the log.
    pub fn append_all(&self, occurrences: &[Occurrence], time: u64) -> Result<(), AuditError> {
        if occurrences.is_empty() {
            return Ok(());
        }
        owner_only_dir()
            .create(&self.dir)
            .map_err(failed(&self.dir))?;
        let mut left = occurrences;
        while let Some((first, after)) = left.split_first() {
            let (rest, later) = after.split_at(after.len().min(AT_ONCE - 1));
            let lock = self.lock()?;
            self.add_after((first, rest), time, |before| self.flush_all(before))?;
            drop(lock);
            left = later;
        }

        Ok(())
    }

    /// Appends the entry each of `occurrences` owes the log, in order, as
    /// [`append_all`](Self::append_all) does, but for those the log holds
    /// already, and returns once all of them are on disk: what an act or a
    /// purge owes the log may then be struck off, whatever crashes
    /// (OPS-07). Two processes that append one at once append it once, as
    /// the log is searched under its lock. An occurrence of no act or
    /// numbered purge may recur alike, so its entry is always appended.
    ///
    /// # Errors
    ///
    /// As [`append_all`](Self::append_all), and when a file cannot be
    /// flushed.
    pub fn append_all_once(&self, occurrences: &[Occurrence], time: u64) -> Result<(), AuditError> {
        if occurrences.is_empty() {
            return Ok(());
        }
        owner_only_dir()
            .create(&self.dir)
            .map_err(failed(&self.dir))?;
        for group in occurrences.chunks(AT_ONCE) {
            // No file but the last is written again, so all are searched
            // before the lock, and under it only what may have grown since:
            // another append waits for no search of the whole log (I9).
            let mut wanted = Wanted::new(group, time)?;
            let last = self.look_for(&mut wanted, 0)?;
            let lock = self.lock()?;
            self.look_for(&mut wanted, last)?;
            let held = wanted.held;
            let mut files: BTreeSet<u32> = held.iter().flatten().copied().collect();
            let new: Vec<Occurrence> = group
                .iter()
                .zip(&held)
                .filter_map(|(occurrence, held)| held.is_none().then_some(*occurrence))
                .collect();
            if let Some((first, rest)) = new.split_first() {
                let added = self.add_after((first, rest), time, |before| self.flush_all(before))?;
                files.insert(added.1);
            }
            self.flush_all(&Vec::from_iter(files))?;
            drop(lock);
        }

        Ok(())
    }

    /// Returns once file `n` is on disk.
    fn flush(&self, n: u32) -> Result<(), AuditError> {
        let path = self.file(n);

        // Opened to write, as a flush needs on every platform.
        File::options()
            .append(true)
            .open(&path)
            .and_then(|file| file.sync_all())
            .map_err(failed(&path))
    }

    /// Returns once the `files` and the log's directory are on disk.
    fn flush_all(&self, files: &[u32]) -> Result<(), AuditError> {
        files.iter().try_for_each(|&n| self.flush(n))?;

        self.flush_dir()
    }

    /// Returns once the log's directory is on disk. A directory opens
    /// for reading on Unix, and syncs; elsewhere the files alone are what
    /// the platform offers.
    #[cfg_attr(
        not(unix),
        expect(clippy::unnecessary_wraps, reason = "only Unix syncs a directory")
    )]
    fn flush_dir(&self) -> Result<(), AuditError> {
        #[cfg(unix)]
        File::open(&self.dir)
            .and_then(|dir| dir.sync_all())
            .map_err(failed(&self.dir))?;

        Ok(())
    }

    /// Looks for the entries `wanted` still lacks in the log's files from
    /// number `from` on, and returns the last file's number. Only a whole
    /// line that names the act or purge of one is parsed: an unfinished
    /// entry is not in the log.
    fn look_for(&self, wanted: &mut Wanted, from: u32) -> Result<u32, AuditError> {
        let numbers = self.numbers()?;
        for &n in numbers.iter().rev().take_while(|n| **n >= from) {
            if wanted.lacking.is_empty() {
                break;
            }
            for line in self.read(n)?.whole.split_terminator('\n') {
                wanted.take(line, n);
            }
        }

        Ok(numbers.last().copied().unwrap_or(from))
    }

    /// Adds the entry reporting `occurrence` after the last one, the lock
    /// held, and returns it with its file's number. Where an append was cut
    /// short, the entry that notes it comes first, in the same write.
    fn add(&self, occurrence: &Occurrence, time: u64) -> Result<(Entry, u32), AuditError> {
        self.add_after((occurrence, &[]), time, |before| self.flush_all(before))
    }

    /// [`add`](Self::add) for `first` and then each of `rest`, in one
    /// write, returning the last entry. `flush` returns once the files it
    /// is given are on disk: it is called before the first write to a new
    /// file, and nothing is written when it fails.
    fn add_after(
        &self,
        (first, rest): (&Occurrence, &[Occurrence]),
        time: u64,
        flush: impl FnOnce(&[u32]) -> Result<(), AuditError>,
    ) -> Result<(Entry, u32), AuditError> {
        let mut tail = self.tail()?;
        let mut lines = String::new();
        if !tail.unfinished.is_empty() {
            let note = Occurrence::UnfinishedEntries {
                entries: &tail.unfinished,
            };
            let note = chained(&note, tail.last.as_ref(), time)?;
            lines.push_str(&format!("{}\n", note.line()?));
            tail.last = Some(note);
        }
        let mut entry = chained(first, tail.last.as_ref(), time)?;
        lines.push_str(&format!("{}\n", entry.line()?));
        for occurrence in rest {
            entry = chained(occurrence, Some(&entry), time)?;
            lines.push_str(&format!("{}\n", entry.line()?));
        }
        if !tail.before.is_empty() {
            flush(&tail.before)?;
        }
        let path = self.file(tail.file);
        owner_only_file()
            .append(true)
            .create(true)
            .open(&path)
            .and_then(|mut file| file.write_all(lines.as_bytes()))
            .map_err(failed(&path))?;

        Ok((entry, tail.file))
    }

    /// How far the log reaches now, between two appends: they wait while
    /// its files' lengths are taken. Nothing is made where there is no
    /// log yet.
    ///
    /// # Errors
    ///
    /// Fails when the lock stays held past its deadline, or the files
    /// cannot be listed.
    pub fn extent(&self) -> Result<Extent, AuditError> {
        if !self.dir.exists() {
            return Ok(Extent(Vec::new()));
        }
        let lock = self.lock()?;
        let lengths = self
            .numbers()?
            .into_iter()
            .map(|n| {
                let path = self.file(n);
                let length = fs::metadata(&path).map_err(failed(&path))?.len();
                Ok((n, length))
            })
            .collect::<Result<_, _>>()?;
        drop(lock);

        Ok(Extent(lengths))
    }

    /// Copies the log into `dir`, made `0700`, each file `0600`, as far
    /// as it reached at `extent`. No append waits: a byte once written
    /// never changes.
    ///
    /// # Errors
    ///
    /// Fails when a file cannot be read or written, or is in `dir`
    /// already.
    pub fn copy_to(&self, dir: &Path, extent: &Extent) -> Result<(), AuditError> {
        owner_only_dir().create(dir).map_err(failed(dir))?;
        for &(n, length) in &extent.0 {
            let (from, to) = (self.file(n), dir.join(name(n)));
            let mut bytes = File::open(&from).map_err(failed(&from))?.take(length);
            owner_only_file()
                .write(true)
                .create_new(true)
                .open(&to)
                .and_then(|mut file| {
                    io::copy(&mut bytes, &mut file)?;
                    file.sync_all()
                })
                .map_err(failed(&to))?;
        }

        Ok(())
    }

    /// Every entry of the log, in order, each checked against the one
    /// before; none when the directory does not exist. An unfinished
    /// entry at the log's end is none of them.
    ///
    /// # Errors
    ///
    /// As [`contents`](Self::contents).
    pub fn entries(&self) -> Result<Vec<Entry>, AuditError> {
        self.contents().map(|c| c.entries)
    }

    /// Checks the whole log, as [`contents`](Self::contents) does.
    ///
    /// # Errors
    ///
    /// As [`contents`](Self::contents), and when the log ends in an
    /// unfinished entry.
    pub fn verify(&self) -> Result<Checked, AuditError> {
        let contents = self.contents()?;
        if let Some(e) = contents.unfinished.first() {
            let why = "ends in an unfinished entry, which the next audit entry notes";
            return Err(broken(e.file, 0, why));
        }

        Ok(Checked {
            files: contents.files,
            entries: contents.entries.len() as u64,
        })
    }

    /// What the log holds: every entry, each checked against the one
    /// before and against the unfinished entries it must note, and the
    /// unfinished ones none notes yet. No append waits, unless the log
    /// seems to end in an unfinished entry: it is then read again between
    /// two appends, as one still being written looks the same.
    ///
    /// # Errors
    ///
    /// Fails, naming where, at the first line that breaks the chain or
    /// does not note what it must, when a file cannot be read, and when
    /// the lock stays held past its deadline.
    pub fn contents(&self) -> Result<Contents, AuditError> {
        let contents = self.read_all()?;
        // A copy of the log has no lock file, and no append.
        if contents.unfinished.is_empty() || !self.dir.join(LOCK).exists() {
            return Ok(contents);
        }
        let lock = self.lock()?;
        let contents = self.read_all();
        drop(lock);

        contents
    }

    /// [`contents`](Self::contents), as the files are now.
    fn read_all(&self) -> Result<Contents, AuditError> {
        let numbers = self.numbers()?;
        let mut entries = Vec::new();
        let mut unfinished = Vec::new();
        for (i, &n) in numbers.iter().enumerate() {
            let text = self.read(n)?;
            if text.is_empty() && i + 1 < numbers.len() {
                return Err(broken(n, 0, EMPTY));
            }
            for (line, e) in parse_lines(n, &text.whole)? {
                follows(&e, entries.last(), &unfinished).map_err(|why| broken(n, line, why))?;
                unfinished.clear();
                entries.push(e);
            }
            unfinished.extend(UnfinishedEntry::of(n, &text.rest));
        }

        Ok(Contents {
            files: numbers.len(),
            entries,
            unfinished,
        })
    }

    /// Where the next entry goes: the last file, or the one after it when
    /// that is full or ends in an unfinished entry. Files are read back
    /// from the last to the one that holds the last whole entry.
    fn tail(&self) -> Result<Tail, AuditError> {
        let numbers = self.numbers()?;
        let newest = numbers.last().copied();
        let mut tail = Tail {
            file: newest.unwrap_or(1),
            last: None,
            unfinished: Vec::new(),
            before: Vec::new(),
        };
        for &n in numbers.iter().rev() {
            let text = self.read(n)?;
            if Some(n) != newest && text.is_empty() {
                return Err(broken(n, 0, EMPTY));
            }
            if Some(n) == newest && !(text.rest.is_empty() && has_room(&text.whole)) {
                tail.file = n + 1;
            }
            if n < tail.file {
                tail.before.push(n);
            }
            tail.unfinished.extend(UnfinishedEntry::of(n, &text.rest));
            tail.last = last_entry(n, &text.whole)?;
            if tail.last.is_some() {
                break;
            }
        }
        tail.unfinished.reverse();

        Ok(tail)
    }

    /// The numbers of the log's files, ascending, which must run from
    /// 1 with no gap; none when the directory does not exist.
    fn numbers(&self) -> Result<Vec<u32>, AuditError> {
        let listing = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            listing => listing.map_err(failed(&self.dir))?,
        };
        let mut numbers = Vec::new();
        for item in listing {
            let item = item.map_err(failed(&self.dir))?;
            numbers.extend(item.file_name().to_str().and_then(file_number));
        }
        numbers.sort_unstable();
        for (want, &n) in (1..).zip(&numbers) {
            if n != want {
                return Err(broken(want, 0, "missing"));
            }
        }

        Ok(numbers)
    }

    /// What file `n` holds.
    fn read(&self, n: u32) -> Result<Text, AuditError> {
        let path = self.file(n);
        let mut whole = fs::read(&path).map_err(failed(&path))?;
        let ended = whole.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        let rest = whole.split_off(ended);
        let whole = String::from_utf8(whole).map_err(|_| broken(n, 0, "not UTF-8"))?;

        Ok(Text { whole, rest })
    }

    /// Takes the lock, trying until its deadline.
    fn lock(&self) -> Result<File, AuditError> {
        let path = self.dir.join(LOCK);
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(&path).map_err(failed(&path))?;
        for _ in 0..LOCK_ATTEMPTS {
            let locked = file
                .try_lock()
                .map(|()| true)
                .or_else(held_elsewhere)
                .map_err(failed(&path))?;
            if locked {
                return Ok(file);
            }
            std::thread::sleep(LOCK_PAUSE);
        }

        Err(AuditError::Busy { path })
    }
}

/// Whether a failed try of the lock only found another process
/// holding it, which a later try may not; any other failure stands.
fn held_elsewhere(e: TryLockError) -> io::Result<bool> {
    let e = io::Error::from(e);

    (e.kind() == io::ErrorKind::WouldBlock)
        .then_some(false)
        .ok_or(e)
}

/// The name of file `n`.
pub(crate) fn name(n: u32) -> String {
    format!("{PREFIX}{n:06}{SUFFIX}")
}

/// The number a log file's name gives it: six digits, from 1.
fn file_number(name: &str) -> Option<u32> {
    let digits = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    let six = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit());

    six.then(|| digits.parse().ok())
        .flatten()
        .filter(|n| *n > 0)
}

/// Whether a file that holds the whole lines `text` takes another entry.
fn has_room(text: &str) -> bool {
    (text.len() as u64) < ROTATE_AT
}

/// The entry reporting `occurrence` at `time` that comes after `last`, or
/// first.
fn chained(occurrence: &Occurrence, last: Option<&Entry>, time: u64) -> Result<Entry, AuditError> {
    let (number, prev) = following(last);

    Entry::next(occurrence, number, time, prev)
}

/// The number and the previous hash of the entry after `last`.
fn following(last: Option<&Entry>) -> (u64, Digest) {
    last.map_or((1, Digest::ZERO), |e| (e.number + 1, e.hash))
}

/// Checks that `e` comes after `last` and notes the `unfinished` entries
/// between them, or none where there is none; else why not.
fn follows(
    e: &Entry,
    last: Option<&Entry>,
    unfinished: &[UnfinishedEntry],
) -> Result<(), &'static str> {
    let (number, prev) = following(last);
    if e.number != number {
        return Err("entry number out of order");
    }
    if e.prev_hash != prev {
        return Err("previous hash is not the entry before");
    }
    if unfinished.is_empty() && e.notes_unfinished() {
        return Err("notes an unfinished entry the log does not keep");
    }
    if !unfinished.is_empty() && !e.notes(unfinished) {
        return Err("does not note the unfinished entry before it");
    }

    Ok(())
}

/// Each of file `n`'s whole lines `text` with its number, from 1, and the
/// entry it holds.
fn parse_lines(n: u32, text: &str) -> Result<Vec<(usize, Entry)>, AuditError> {
    (1..)
        .zip(text.split_terminator('\n'))
        .map(|(line, whole)| {
            Entry::parse(whole)
                .map(|e| (line, e))
                .map_err(|why| broken(n, line, why))
        })
        .collect()
}

/// The last entry of file `n`'s whole lines `text`.
fn last_entry(n: u32, text: &str) -> Result<Option<Entry>, AuditError> {
    text.split_terminator('\n')
        .next_back()
        .map(|whole| Entry::parse(whole).map_err(|why| broken(n, text.matches('\n').count(), why)))
        .transpose()
}

/// The entries of some occurrences, as a search of the log finds them.
struct Wanted {
    /// The act or purge each one names.
    names: BTreeSet<String>,
    /// What each one not found yet says, and which occurrence it is of.
    lacking: BTreeMap<Said, usize>,
    /// The file that holds each occurrence's entry, once found.
    held: Vec<Option<u32>>,
}

impl Wanted {
    /// The entries of `occurrences`, but of those that may recur alike,
    /// which no search finds.
    fn new(occurrences: &[Occurrence], time: u64) -> Result<Self, AuditError> {
        let mut names = BTreeSet::new();
        let mut lacking = BTreeMap::new();
        for (i, occurrence) in occurrences.iter().enumerate() {
            if let Some(name) = occurrence.identity() {
                names.insert(name);
                lacking.insert(said(Entry::next(occurrence, 1, time, Digest::ZERO)?), i);
            }
        }

        Ok(Self {
            names,
            lacking,
            held: vec![None; occurrences.len()],
        })
    }

    /// Notes that file `n` holds the entry `line` is, if it is one of
    /// these.
    fn take(&mut self, line: &str, n: u32) {
        if !self.names.iter().any(|name| line.contains(name)) {
            return;
        }
        let found = Entry::parse(line)
            .ok()
            .and_then(|entry| self.lacking.remove(&said(entry)));
        if let Some(i) = found {
            self.held[i] = Some(n);
        }
    }
}

/// An entry's act, kind, operation and detail.
type Said = (Option<String>, String, String, String);

/// What `entry` says, and of which act: what no other entry of an act or
/// a numbered purge says.
fn said(entry: Entry) -> Said {
    let act = entry.act.map(|act| act.to_string());

    (act, entry.kind, entry.operation, entry.detail)
}

fn broken(n: u32, line: usize, why: &'static str) -> AuditError {
    AuditError::Broken {
        file: name(n),
        line,
        why,
    }
}

fn failed(path: &Path) -> impl FnOnce(io::Error) -> AuditError + '_ {
    move |source| AuditError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn owner_only_file() -> fs::OpenOptions {
    #[cfg_attr(not(unix), expect(unused_mut, reason = "only Unix sets a mode"))]
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);

    options
}

fn owner_only_dir() -> fs::DirBuilder {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);

    builder
}

#[cfg(test)]
mod tests;
