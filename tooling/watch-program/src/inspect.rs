//! Looks at what the check left of each name it used, after its run,
//! and writes the report's facts.

use std::collections::{BTreeSet, VecDeque};
use std::fs::{self, Metadata};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::UNIX_EPOCH;

use sha2::{Digest, Sha256};

use crate::observe::{Accesses, absolute, holder};
use crate::program::{Needs, needs, open_file};
use crate::report::{FileAccessReport, Found, Kind, Program, Reason};
use crate::system::{harmless, leads_out, volatile};

/// When the check started, as the file system stamps a change.
pub type Stamp = (i64, i64);

/// The change time of `path`.
pub fn stamp(path: &Path) -> io::Result<Stamp> {
    let meta = fs::symlink_metadata(path)?;
    Ok((meta.ctime(), meta.ctime_nsec()))
}

/// A name with every link on the way followed.
pub struct Resolved {
    /// Each link met, with the target it held.
    links: Vec<(String, String)>,
    pub path: String,
    /// A link the walk could not follow as the kernel would.
    odd: Option<String>,
}

fn parts(path: &str) -> impl DoubleEndedIterator<Item = String> + '_ {
    path.split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .map(str::to_owned)
}

/// The entry a name makes or removes: the links on the way to it are
/// followed, and a link at the name itself is the entry.
fn entry(path: &str) -> String {
    let at = Path::new(path);
    let holder = at.parent().and_then(Path::to_str);
    let name = at.file_name().and_then(|n| n.to_str());
    match holder.zip(name) {
        Some((holder, name)) => format!("{}/{name}", resolve(holder).path.trim_end_matches('/')),
        None => resolve(path).path,
    }
}

pub fn resolve(path: &str) -> Resolved {
    let (mut links, mut odd) = (Vec::new(), None);
    let mut left: VecDeque<String> = parts(path).collect();
    let mut at = "/".to_owned();
    while let Some(part) = left.pop_front() {
        if part == ".." {
            at = holder(&at).to_owned();
            continue;
        }
        let next = absolute(&at, &part);
        // The trace tells where such a link leads for a file opened by
        // its very name, and for nothing else.
        if leads_out(&next) && (next != path || !left.is_empty()) {
            odd = Some(next.clone());
        }
        let target = match (!volatile(&next)).then(|| fs::read_link(&next)) {
            Some(Ok(target)) => target,
            // Anything but "no link" or "nothing there" hides one.
            read => {
                if let Some(Err(e)) = read
                    && e.kind() != io::ErrorKind::InvalidInput
                    && !missing(&e)
                {
                    odd = Some(next.clone());
                }
                at = next;
                continue;
            }
        };
        // The kernel stops at forty links; so does this walk.
        if links.len() >= 40 {
            odd = Some(next.clone());
            at = next;
            break;
        }
        let Ok(target) = target.into_os_string().into_string() else {
            odd = Some(next.clone());
            at = next;
            continue;
        };
        parts(&target).rev().for_each(|p| left.push_front(p));
        if target.starts_with('/') {
            at = "/".to_owned();
        }
        links.push((next, target));
    }
    Resolved {
        links,
        path: at,
        odd,
    }
}

/// What a name nothing had led to.
fn absent() -> Found {
    Found {
        kind: Kind::Absent,
        mode: None,
        size: None,
        target: None,
    }
}

/// What the entry `meta` describes, or a name nothing has.
fn found(meta: Option<&Metadata>) -> Found {
    let Some(meta) = meta else {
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
        size: meta.is_file().then_some(meta.len()),
        target: None,
    }
}

/// Whether `error` says nothing has the name.
fn missing(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// Whether `folder` holds `name`. One that cannot be told counts as
/// held, which refuses.
fn holds(folder: &Path, name: &str) -> bool {
    fs::metadata(folder.join(name)).map_or_else(|e| !missing(&e), |_| true)
}

fn digest(path: &str) -> io::Result<String> {
    hash_of(open_file(path)?)
}

fn hash_of(mut file: impl Read) -> io::Result<String> {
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
        .find(|folder| holds(folder, ".git"))
}

/// What cargo leaves at the top of a build folder, or of one of its
/// profiles.
const BUILD_MARKS: [&str; 3] = ["CACHEDIR.TAG", ".rustc_info.json", ".cargo-lock"];

/// The folders of the toolchain that hold such a mark and no build: the
/// registry and git caches of cargo's home, and rustup's.
fn caches(report: &FileAccessReport) -> Vec<String> {
    let value = |name: &str| report.environment.get(name).cloned().flatten();
    let home = |name: &str, under: &str| {
        let under_home = || value("HOME").map(|home| absolute(&home, under));
        value(name).or_else(under_home)
    };
    let cargo = home("CARGO_HOME", ".cargo");
    let kept = cargo
        .iter()
        .flat_map(|c| ["registry", "git"].map(|k| absolute(c, k)));
    let rustup = home("RUSTUP_HOME", ".rustup");
    kept.chain(rustup).map(|f| resolve(&f).path).collect()
}

/// The names in the folder at `path`. One that is not text is an error.
fn entries(path: &str) -> io::Result<Vec<String>> {
    fs::read_dir(path)?
        .map(|entry| {
            let name = entry?.file_name().into_string();
            name.map_err(|_| io::Error::other("a name is not text"))
        })
        .collect()
}

/// Reads a file and returns the digest of its contents.
type Digester = fn(&str) -> io::Result<String>;

/// Writes what the run left into the report.
struct Inspector<'a> {
    report: &'a mut FileAccessReport,
    checkout: &'a str,
    since: Stamp,
    outputs: BTreeSet<String>,
    changed: BTreeSet<String>,
    /// The digest of a file's contents.
    digest: Digester,
    /// The build folder the check was given.
    build: Option<String>,
    caches: Vec<String>,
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
        let tagged =
            |folder: &Path| folder.starts_with(self.checkout) && holds(folder, "CACHEDIR.TAG");
        let path = Path::new(path);
        if named.is_some_and(|b| path.starts_with(b)) || path.ancestors().skip(1).any(tagged) {
            let detail = path.display().to_string();
            self.report.refuse(Reason::EarlierBuild, detail);
        }
    }

    /// Refuses a use of a build folder outside the checkout, however it
    /// was named: another checkout may build into it.
    fn shared(&mut self, path: &str) {
        let path = self.follow(path);
        let at = Path::new(&path);
        let cached = self.caches.iter().any(|c| at.starts_with(c));
        // The rest of `/dev` stays in: `/dev/shm` holds real folders.
        if harmless(&path) || cached || at.starts_with(self.checkout) {
            return;
        }
        let marked = |folder: &&Path| BUILD_MARKS.iter().any(|m| holds(folder, m));
        if let Some(folder) = at.ancestors().find(marked) {
            let detail = folder.display().to_string();
            self.report.refuse(Reason::OtherCheckout, detail);
        }
    }

    /// The path a name leads to, noting each link on the way.
    fn follow(&mut self, path: &str) -> String {
        let resolved = resolve(path);
        if let Some(link) = resolved.odd {
            self.unreadable(&link, &io::Error::other("link not followed"));
        }
        for (link, target) in resolved.links {
            let met = self.look(&link);
            met.into_iter()
                .for_each(|meta| self.met(&link, &target, meta.as_ref()));
        }
        resolved.path
    }

    /// Reports one link met on the way, as the check's own where the
    /// check made it.
    fn met(&mut self, link: &str, target: &str, meta: Option<&Metadata>) {
        let own = self.made(link);
        if !own {
            self.settled(link, meta);
        }
        let found = Found {
            target: Some(target.to_owned()),
            ..found(meta)
        };
        let names = if own {
            &mut self.report.own.names
        } else {
            &mut self.report.names
        };
        names.insert(link.to_owned(), found);
    }

    /// The entry at `path`, `Some(None)` where nothing has the name. A
    /// name that cannot be looked at is refused and not reported.
    fn look(&mut self, path: &str) -> Option<Option<Metadata>> {
        match fs::symlink_metadata(path) {
            Ok(meta) => Some(Some(meta)),
            Err(e) if missing(&e) => Some(None),
            Err(e) => {
                self.unreadable(path, &e);
                None
            }
        }
    }

    /// Refuses an input whose entry changed after the run began. A
    /// folder the check wrote into changes by the check's own hand.
    fn settled(&mut self, path: &str, meta: Option<&Metadata>) {
        let Some(meta) = meta else {
            return;
        };
        let own = meta.is_dir() && self.changed.contains(path);
        if !own && (meta.ctime(), meta.ctime_nsec()) > self.since {
            self.report.refuse(Reason::InputChanged, path);
        }
    }

    fn name(&mut self, path: &str, there: Option<bool>) {
        let path = self.follow(path);
        let now = if volatile(&path) && there == Some(false) {
            absent()
        } else if volatile(&path) {
            Found {
                kind: Kind::Other,
                ..absent()
            }
        } else if self.made(&path) {
            // What the check made was no input, but that it was
            // missing before is.
            if there != Some(false) {
                if let Some(meta) = self.look(&path) {
                    self.report.own.names.insert(path, found(meta.as_ref()));
                }
                return;
            }
            absent()
        } else {
            let Some(meta) = self.look(&path) else {
                return;
            };
            if there.is_some_and(|there| there == meta.is_none()) {
                self.report.refuse(Reason::InputChanged, path.as_str());
            }
            self.settled(&path, meta.as_ref());
            found(meta.as_ref())
        };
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
        let special = meta.as_ref().is_ok_and(|m| !m.is_file() && !m.is_dir());
        // Under /dev only the harmless devices are no file of another's.
        let device = Path::new(path).starts_with("/dev");
        if (special || device) && !harmless(path) {
            return self.report.refuse(Reason::SpecialFile, path);
        }
        // The running system's names come and go, and hold no digest.
        if volatile(path) {
            self.report.opened.insert(path.to_owned(), None);
            return;
        }
        match meta {
            Ok(meta) if meta.is_file() => {}
            Ok(_) => return,
            Err(e) => return self.unreadable(path, &e),
        }
        let sum = (self.digest)(path)
            .map_err(|e| self.unreadable(path, &e))
            .ok();
        self.report.opened.insert(path.to_owned(), sum);
    }

    fn opened(&mut self, path: &str) {
        let path = self.follow(path);
        if self.made(&path) {
            self.report.own.opened.insert(path);
        } else {
            self.belongs(&path);
            self.built_earlier(&path);
            self.file(&path);
        }
    }

    /// Notes a file opened without reading what it held before.
    fn wrote(&mut self, path: &str) {
        let path = self.follow(path);
        if !self.report.opened.contains_key(&path) {
            self.report.own.opened.insert(path);
        }
    }

    fn listed(&mut self, path: &str) {
        let path = self.follow(path);
        if self.made(&path) {
            let names = match entries(&path) {
                Ok(all) => all.into_iter().collect(),
                // The check removed it again.
                Err(e) if missing(&e) => BTreeSet::new(),
                Err(e) => return self.unreadable(&path, &e),
            };
            self.report.own.folders.insert(path, names);
            return;
        }
        if Path::new(&path).starts_with("/dev/shm") {
            return self.report.refuse(Reason::SpecialFile, path);
        }
        let mut names = BTreeSet::new();
        if !volatile(&path) {
            self.belongs(&path);
            match entries(&path) {
                Ok(all) => {
                    let (own, there): (BTreeSet<_>, BTreeSet<_>) = all
                        .into_iter()
                        .partition(|name| self.made(&absolute(&path, name)));
                    names = there;
                    if !own.is_empty() {
                        self.report.own.folders.insert(path.clone(), own);
                    }
                }
                Err(e) if missing(&e) => self
                    .report
                    .refuse(Reason::InputChanged, format!("{path}: {e}")),
                Err(e) => self.unreadable(&path, &e),
            }
        }
        self.report.folders.insert(path, names);
    }

    /// Refuses a read of another checkout.
    fn belongs(&mut self, path: &str) {
        // Looked at here, such a link leads to what this process uses.
        if harmless(path) {
            return;
        }
        let checkout = Path::new(self.checkout);
        let other = repository(path).filter(|r| !checkout.starts_with(r) && *r != checkout);
        if other.is_some() {
            self.report.refuse(Reason::OtherCheckout, path);
        }
    }

    fn program(&mut self, path: &str) {
        let path = self.follow(path);
        // What runs from there may be any process's, and has no digest.
        if volatile(&path) {
            return self.report.refuse(Reason::SpecialFile, path);
        }
        let mut program = Program::default();
        if !self.made(&path) {
            self.belongs(&path);
            self.built_earlier(&path);
            program.sha256 = (self.digest)(&path)
                .map_err(|e| self.unreadable(&path, &e))
                .ok();
        }
        let mut next = path.clone();
        // The kernel follows at most four interpreters.
        for _ in 0..5 {
            match needs(&next) {
                Ok(Needs::Interpreter(name)) => {
                    let Some(path) = self.needed(&name) else {
                        break;
                    };
                    next = path;
                    program.interpreter.get_or_insert_with(|| next.clone());
                }
                Ok(Needs::Loader(name)) => {
                    program.loader = self.needed(&name);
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
    fn needed(&mut self, name: &str) -> Option<String> {
        // The kernel reads a relative one in the process's folder,
        // which is not known here.
        if !name.starts_with('/') {
            self.unreadable(name, &io::Error::other("relative interpreter"));
            return None;
        }
        self.name(name, Some(true));
        let path = resolve(name).path;
        self.opened(&path);
        Some(path)
    }
}

/// Drops the size of each file whose digest the report holds, so that a
/// change of its contents shows there alone and not in its name too.
fn leave_to_digests(report: &mut FileAccessReport) {
    let started = report.programs.iter().map(|(path, p)| (path, &p.sha256));
    for (path, sum) in report.opened.iter().chain(started) {
        if let (Some(_), Some(found)) = (sum, report.names.get_mut(path)) {
            found.size = None;
        }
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
    let resolved = |names: &BTreeSet<String>| -> BTreeSet<String> {
        names.iter().map(|n| resolve(n).path).collect()
    };
    let build = report
        .environment
        .get("CARGO_TARGET_DIR")
        .cloned()
        .flatten();
    // A name the check overwrote may be one it used before under
    // another spelling: what is older than the run stays an input.
    let used = accesses.names.keys().chain(&accesses.opened);
    let aliases: BTreeSet<String> = used
        .filter(|n| !accesses.outputs.contains(*n))
        .map(|n| resolve(n).path)
        .collect();
    let mut outputs: BTreeSet<String> = accesses.outputs.iter().map(|n| entry(n)).collect();
    let mut untold = Vec::new();
    outputs.retain(|p| {
        if !aliases.contains(p) {
            return true;
        }
        match birth(p) {
            Ok(born) => born > since,
            Err(e) => {
                untold.push(format!("{p}: {e}"));
                true
            }
        }
    });
    for detail in untold {
        report.refuse(Reason::TraceUnreadable, detail);
    }
    let mut inspector = Inspector {
        caches: caches(report),
        build: build.map(|folder| resolve(&absolute(start, &folder)).path),
        outputs,
        changed: resolved(&accesses.changed),
        report,
        checkout,
        since,
        digest,
    };
    accesses.unsure.iter().for_each(|p| inspector.born(p));
    for (name, there) in &accesses.names {
        inspector.name(name, *there);
    }
    // An entry is made or removed only in a folder that is there.
    for folder in &accesses.changed {
        inspector.name(folder, Some(true));
    }
    accesses.opened.iter().for_each(|p| inspector.opened(p));
    accesses.written.iter().for_each(|p| inspector.wrote(p));
    accesses.listed.iter().for_each(|p| inspector.listed(p));
    accesses.programs.iter().for_each(|p| inspector.program(p));
    let used = accesses.opened.iter().chain(&accesses.programs);
    let written = accesses.written.iter().chain(&accesses.outputs);
    let written = written.chain(&accesses.changed);
    for path in used.chain(&accesses.listed).chain(written) {
        inspector.shared(path);
    }
    leave_to_digests(report);
    report.not_stored.extend(accesses.not_stored);
}

#[cfg(test)]
mod tests;
