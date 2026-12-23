//! Looks at what the check left of each name it used, after its run,
//! and writes the report's facts.

use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::UNIX_EPOCH;

use sha2::{Digest, Sha256};

use crate::observe::{Accesses, absolute, holder};
use crate::program::{Needs, needs};
use crate::report::{FileAccessReport, Found, Kind, Program, Reason};

/// When the check started, as the file system stamps a change.
pub type Stamp = (i64, i64);

/// The change time of `path`.
pub fn stamp(path: &Path) -> io::Result<Stamp> {
    let meta = fs::symlink_metadata(path)?;
    Ok((meta.ctime(), meta.ctime_nsec()))
}

/// Names whose contents are the running system's, not a file's.
fn volatile(path: &str) -> bool {
    ["/proc", "/sys", "/dev"]
        .iter()
        .any(|root| Path::new(path).starts_with(root))
}

/// A name with every link on the way followed.
struct Resolved {
    /// Each link met, with the target it held.
    links: Vec<(String, String)>,
    path: String,
}

fn parts(path: &str) -> impl DoubleEndedIterator<Item = String> + '_ {
    path.split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .map(str::to_owned)
}

fn resolve(path: &str) -> Resolved {
    let mut links = Vec::new();
    let mut left: VecDeque<String> = parts(path).collect();
    let mut at = "/".to_owned();
    while let Some(part) = left.pop_front() {
        if part == ".." {
            at = holder(&at).to_owned();
            continue;
        }
        let next = absolute(&at, &part);
        // The kernel stops at forty links; so does this walk.
        let target = (!volatile(&next) && links.len() < 40)
            .then(|| fs::read_link(&next).ok())
            .flatten();
        let Some(target) = target else {
            at = next;
            continue;
        };
        let target = target.to_string_lossy().into_owned();
        parts(&target).rev().for_each(|p| left.push_front(p));
        if target.starts_with('/') {
            at = "/".to_owned();
        }
        links.push((next, target));
    }
    Resolved { links, path: at }
}

/// What a name nothing had led to.
fn absent() -> Found {
    Found {
        kind: Kind::Absent,
        mode: None,
        target: None,
    }
}

fn found(path: &str) -> Found {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return absent();
    };
    let kind = if meta.is_file() {
        Kind::File
    } else if meta.is_dir() {
        Kind::Folder
    } else if meta.is_symlink() {
        Kind::Link
    } else {
        Kind::Other
    };
    Found {
        kind,
        mode: Some(meta.mode() & 0o7777),
        target: None,
    }
}

fn digest(path: &str) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut block = [0; 8192];
    loop {
        let read = file.read(&mut block)?;
        if read == 0 {
            break;
        }
        hash.update(&block[..read]);
    }
    let bytes = hash.finalize();
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Fails unless `path` leads to a file: reading a pipe may never end.
fn regular(path: &str) -> io::Result<()> {
    if fs::metadata(path)?.is_file() {
        Ok(())
    } else {
        Err(io::Error::other("not a file"))
    }
}

/// Devices whose reads hold no file of the machine's, and the names of
/// the check's own descriptors.
fn harmless(path: &str) -> bool {
    let own = ["/dev/fd", "/dev/stdin", "/dev/stdout", "/dev/stderr"];
    let device = ["null", "zero", "full", "urandom", "random", "tty"];
    ["/proc", "/sys"]
        .iter()
        .chain(&own)
        .any(|root| Path::new(path).starts_with(root))
        || path
            .strip_prefix("/dev/")
            .is_some_and(|name| device.contains(&name))
}

/// When `path` was born, as the file system stamps it.
fn birth(path: &str) -> io::Result<Stamp> {
    let born = fs::symlink_metadata(path)?.created()?;
    let age = born.duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
    let seconds = i64::try_from(age.as_secs()).map_err(io::Error::other)?;
    Ok((seconds, i64::from(age.subsec_nanos())))
}

/// The nearest folder above `path`, or `path` itself, that holds a
/// `.git`.
fn repository(path: &str) -> Option<&Path> {
    Path::new(path)
        .ancestors()
        .find(|folder| folder.join(".git").exists())
}

/// Reads a file and returns the digest of its contents.
type Digester = fn(&str) -> io::Result<String>;

/// Writes what the run left into the report.
struct Inspector<'a> {
    report: &'a mut FileAccessReport,
    checkout: &'a str,
    start: &'a str,
    since: Stamp,
    outputs: BTreeSet<String>,
    changed: BTreeSet<String>,
    /// The digest of a file's contents.
    digest: Digester,
    /// The build folder the check was given.
    build: Option<String>,
}

impl Inspector<'_> {
    fn made(&self, path: &str) -> bool {
        Path::new(path)
            .ancestors()
            .any(|a| a.to_str().is_some_and(|a| self.outputs.contains(a)))
    }

    /// Refuses a file an earlier run built: its sources are not read,
    /// so the report would not hold what the run rests on.
    fn built_earlier(&mut self, path: &str) {
        let named = self.build.as_deref();
        let tagged = |folder: &Path| {
            folder.starts_with(self.checkout) && folder.join("CACHEDIR.TAG").is_file()
        };
        let path = Path::new(path);
        if named.is_some_and(|b| path.starts_with(b)) || path.ancestors().skip(1).any(tagged) {
            let detail = path.display().to_string();
            self.report.refuse(Reason::EarlierBuild, detail);
        }
    }

    /// The path a name leads to, noting each link on the way.
    fn follow(&mut self, path: &str) -> String {
        let resolved = resolve(path);
        for (link, target) in resolved.links {
            if self.made(&link) {
                continue;
            }
            let found = Found {
                target: Some(target),
                ..found(&link)
            };
            self.settled(&link);
            self.report.names.insert(link, found);
        }
        resolved.path
    }

    /// Refuses an input whose entry changed after the run began. A
    /// folder the check wrote into changes by the check's own hand.
    fn settled(&mut self, path: &str) {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return;
        };
        let own = meta.is_dir() && self.changed.contains(path);
        if !own && (meta.ctime(), meta.ctime_nsec()) > self.since {
            self.report.refuse(Reason::InputChanged, path);
        }
    }

    fn name(&mut self, path: &str, there: Option<bool>) {
        let path = self.follow(path);
        let mut now = found(&path);
        if volatile(&path) {
            now = Found {
                kind: Kind::Other,
                mode: None,
                target: None,
            };
        } else if self.made(&path) {
            // What the check made was no input, but that it was
            // missing before is.
            if there != Some(false) {
                return;
            }
            now = absent();
        } else {
            if there.is_some_and(|there| there == (now.kind == Kind::Absent)) {
                self.report.refuse(Reason::InputChanged, path.as_str());
            }
            self.settled(&path);
        }
        self.report.names.insert(path, now);
    }

    /// Tells whether the check made the file at `path`, which it opened
    /// so that it may have.
    fn born(&mut self, path: &str) {
        let path = resolve(path).path;
        if volatile(&path) {
            return;
        }
        match birth(&path) {
            Ok(born) if born > self.since => {
                self.report.names.insert(path.clone(), absent());
                self.outputs.insert(path);
            }
            Ok(_) => {}
            Err(e) => self.unreadable(&path, &e),
        }
    }

    /// Notes a file whose contents are an input.
    fn file(&mut self, path: &str) {
        let meta = fs::metadata(path);
        let regular = meta.as_ref().is_ok_and(fs::Metadata::is_file);
        let special = meta.is_ok_and(|m| !m.is_file() && !m.is_dir());
        if special && !harmless(path) {
            return self.report.refuse(Reason::SpecialFile, path);
        }
        let sum = match (volatile(path), regular) {
            (true, _) => None,
            (false, false) => return,
            (false, true) => (self.digest)(path)
                .map_err(|e| self.unreadable(path, &e))
                .ok(),
        };
        self.report.opened.insert(path.to_owned(), sum);
    }

    fn opened(&mut self, path: &str) {
        let path = self.follow(path);
        if !self.made(&path) {
            self.belongs(&path);
            self.built_earlier(&path);
            self.file(&path);
        }
    }

    fn listed(&mut self, path: &str) {
        let path = self.follow(path);
        if self.made(&path) {
            return;
        }
        let mut names = BTreeSet::new();
        if !volatile(&path) {
            self.belongs(&path);
            match fs::read_dir(&path) {
                Ok(entries) => names.extend(
                    entries
                        .filter_map(Result::ok)
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .filter(|name| !self.made(&absolute(&path, name))),
                ),
                Err(e) => self
                    .report
                    .refuse(Reason::InputChanged, format!("{path}: {e}")),
            }
        }
        self.report.folders.insert(path, names);
    }

    /// Refuses a read of another checkout.
    fn belongs(&mut self, path: &str) {
        let checkout = Path::new(self.checkout);
        let other = repository(path).filter(|r| !checkout.starts_with(r) && *r != checkout);
        if other.is_some() {
            self.report.refuse(Reason::OtherCheckout, path);
        }
    }

    fn program(&mut self, path: &str) {
        let path = self.follow(path);
        if volatile(&path) {
            return;
        }
        let mut program = Program::default();
        if !self.made(&path) {
            self.belongs(&path);
            self.built_earlier(&path);
            program.sha256 = regular(&path)
                .and_then(|()| (self.digest)(&path))
                .map_err(|e| self.unreadable(&path, &e))
                .ok();
        }
        let mut next = path.clone();
        // The kernel follows at most four interpreters.
        for _ in 0..5 {
            match regular(&next).and_then(|()| needs(&next)) {
                Ok(Needs::Interpreter(name)) => {
                    next = self.needed(&name);
                    program.interpreter.get_or_insert_with(|| next.clone());
                }
                Ok(Needs::Loader(name)) => {
                    program.loader = Some(self.needed(&name));
                    break;
                }
                Ok(Needs::Nothing) => break,
                Err(e) => {
                    self.unreadable(&next, &e);
                    break;
                }
            }
        }
        self.report.programs.insert(path, program);
    }

    fn unreadable(&mut self, path: &str, error: &io::Error) {
        self.report
            .refuse(Reason::TraceUnreadable, format!("{path}: {error}"));
    }

    /// Notes an interpreter or loader as an input of its own.
    fn needed(&mut self, name: &str) -> String {
        let name = absolute(self.start, name);
        self.name(&name, Some(true));
        let path = resolve(&name).path;
        self.opened(&path);
        path
    }
}

/// Fills `report` from what `accesses` used, for a check of `checkout`
/// started in `start` at `since`.
pub fn inspect(
    report: &mut FileAccessReport,
    accesses: Accesses,
    checkout: &str,
    start: &str,
    since: Stamp,
) {
    let resolved = |names: &BTreeSet<String>| names.iter().map(|n| resolve(n).path).collect();
    let build = report
        .environment
        .get("CARGO_TARGET_DIR")
        .cloned()
        .flatten();
    let mut inspector = Inspector {
        build: build.map(|folder| resolve(&absolute(start, &folder)).path),
        outputs: resolved(&accesses.outputs),
        changed: resolved(&accesses.changed),
        report,
        checkout,
        start,
        since,
        digest,
    };
    accesses.unsure.iter().for_each(|p| inspector.born(p));
    for (name, there) in &accesses.names {
        inspector.name(name, *there);
    }
    accesses.opened.iter().for_each(|p| inspector.opened(p));
    accesses.listed.iter().for_each(|p| inspector.listed(p));
    accesses.programs.iter().for_each(|p| inspector.program(p));
    report.not_stored.extend(accesses.not_stored);
}

#[cfg(test)]
mod tests;
