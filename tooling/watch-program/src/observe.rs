//! Follows the events of a trace and notes every name the check's
//! processes used, against the folder each stood in.

use std::collections::{BTreeMap, BTreeSet};

use crate::report::{NotStored, Reason};
use crate::system::{followed, harmless, leads_out};
use crate::trace::{Call, Event, annotation, string};

/// What the check's processes did with names, as absolute paths not yet
/// resolved.
#[derive(Debug, Default)]
pub struct Accesses {
    /// Every name used, with whether it was there when first used.
    pub names: BTreeMap<String, Option<bool>>,
    /// Files opened so that they could be read.
    pub opened: BTreeSet<String>,
    /// Files opened otherwise: made by the open, or only written.
    pub written: BTreeSet<String>,
    pub listed: BTreeSet<String>,
    pub programs: BTreeSet<String>,
    /// Names the check made before it could have read them.
    pub outputs: BTreeSet<String>,
    /// Names opened so that they may have been made, not looked up
    /// before: only what is there after the run can tell.
    pub unsure: BTreeSet<String>,
    /// Folders in which the check made or removed an entry.
    pub changed: BTreeSet<String>,
    pub not_stored: BTreeSet<NotStored>,
}

/// What a call does with one of its path arguments.
#[derive(Debug, Clone, Copy)]
enum Role {
    Look,
    Open,
    Exec,
    Move,
    Make,
    Remove,
}

/// A path argument: the descriptor it is relative to, where it is, and
/// its role.
type Path = (Option<usize>, usize, Role);

fn paths(name: &str) -> Option<&'static [Path]> {
    use Role::{Exec, Look, Make, Move, Open, Remove};
    Some(match name {
        "open" => &[(None, 0, Open)],
        "openat" | "openat2" => &[(Some(0), 1, Open)],
        "stat" | "lstat" | "access" | "readlink" | "statfs" | "truncate" | "getxattr"
        | "lgetxattr" | "listxattr" | "llistxattr" | "setxattr" | "lsetxattr" | "removexattr"
        | "lremovexattr" | "chmod" | "chown" | "lchown" | "utime" | "utimes" => &[(None, 0, Look)],
        "newfstatat" | "statx" | "faccessat" | "faccessat2" | "readlinkat" | "fchmodat"
        | "fchmodat2" | "fchownat" | "utimensat" | "futimesat" | "name_to_handle_at" => {
            &[(Some(0), 1, Look)]
        }
        "inotify_add_watch" => &[(None, 1, Look)],
        "chdir" => &[(None, 0, Move)],
        "execve" => &[(None, 0, Exec)],
        "execveat" => &[(Some(0), 1, Exec)],
        "creat" | "mkdir" | "mknod" => &[(None, 0, Make)],
        "mkdirat" | "mknodat" => &[(Some(0), 1, Make)],
        "unlink" | "rmdir" => &[(None, 0, Remove)],
        "unlinkat" => &[(Some(0), 1, Remove)],
        "rename" => &[(None, 0, Remove), (None, 1, Make)],
        "renameat" | "renameat2" => &[(Some(0), 1, Remove), (Some(2), 3, Make)],
        "link" => &[(None, 0, Look), (None, 1, Make)],
        "linkat" => &[(Some(0), 1, Look), (Some(2), 3, Make)],
        "symlink" => &[(None, 1, Make)],
        "symlinkat" => &[(Some(1), 2, Make)],
        _ => return None,
    })
}

/// Calls of the traced classes that name no file.
const NAMELESS: &[&str] = &[
    "accept",
    "accept4",
    "exit",
    "exit_group",
    "getcwd",
    "getpeername",
    "getsockname",
    "getsockopt",
    "listen",
    "recvfrom",
    "recvmmsg",
    "recvmsg",
    "setsockopt",
    "shutdown",
    "socket",
    "socketpair",
    "umask",
    "wait4",
    "waitid",
];

const CLONES: &[&str] = &["clone", "clone3", "fork", "vfork"];

/// Calls that signal the process their first argument names.
const SIGNALS: &[&str] = &[
    "kill",
    "rt_sigqueueinfo",
    "rt_tgsigqueueinfo",
    "tgkill",
    "tkill",
];

/// The address a socket call names, as the trace writes it.
struct Address<'a> {
    family: &'a str,
    /// The path of a unix socket that has a name in the file system.
    path: Option<String>,
}

fn address(call: &Call) -> Option<Address<'_>> {
    let (_, from) = call.args.iter().find_map(|a| a.split_once("sa_family="))?;
    let family = from.split([',', '}']).next().unwrap_or(from);
    let path = from.split_once("sun_path=").and_then(|(_, p)| {
        let end = p.strip_prefix('"')?.find('"')?;
        string(&p[..end + 2])
    });
    Some(Address { family, path })
}

/// The folder each process stands in. Threads share theirs.
struct Folders {
    /// Child to parent, and whether they share the folder.
    parents: BTreeMap<u32, (u32, bool)>,
    of: BTreeMap<u32, usize>,
    all: Vec<String>,
    start: String,
}

impl Folders {
    /// Whether `pid` is a process or thread of the check.
    fn knows(&self, pid: u32) -> bool {
        self.of.contains_key(&pid) || self.parents.contains_key(&pid)
    }

    fn new(events: &[Event], start: &str) -> Self {
        let mut parents = BTreeMap::new();
        for event in events {
            let Event::Call(call) = event else { continue };
            if !CLONES.contains(&call.name.as_str()) {
                continue;
            }
            if let Some(child) = call.value() {
                let shares = call.args.iter().any(|a| a.contains("CLONE_FS"));
                parents.insert(child, (call.pid, shares));
            }
        }
        Self {
            parents,
            of: BTreeMap::new(),
            all: Vec::new(),
            start: start.to_owned(),
        }
    }

    /// The index of `pid`'s folder, taken from its parent's on first
    /// use. A process with no known parent stands where the check
    /// started.
    fn index(&mut self, pid: u32) -> usize {
        if let Some(&index) = self.of.get(&pid) {
            return index;
        }
        let index = match self.parents.remove(&pid) {
            Some((parent, true)) => self.index(parent),
            Some((parent, false)) => {
                let parent = self.index(parent);
                let folder = self.all[parent].clone();
                self.all.push(folder);
                self.all.len() - 1
            }
            None => {
                self.all.push(self.start.clone());
                self.all.len() - 1
            }
        };
        self.of.insert(pid, index);
        index
    }
}

/// `path` as an absolute path, read in `folder`.
pub fn absolute(folder: &str, path: &str) -> String {
    if path.starts_with('/') {
        path.to_owned()
    } else if path.is_empty() {
        folder.to_owned()
    } else {
        format!("{}/{path}", folder.trim_end_matches('/'))
    }
}

/// The folder that holds `path`.
pub fn holder(path: &str) -> &str {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some(("", _)) | None => "/",
        Some((folder, _)) => folder,
    }
}

/// The file an open of `path` reached, `None` when the trace does not
/// tell. Where a link to what a process has open leads, only the kernel
/// knows: the trace writes its answer after the descriptor.
fn reached(path: &str, flags: &str, call: &Call) -> Option<String> {
    // A file only written there was named when it was opened, or is the
    // caller's log.
    let output = flags.contains("O_WRONLY");
    if !call.succeeded() || !leads_out(path) || output {
        return Some(path.to_owned());
    }
    let real = annotation(&call.result)?;
    // A pipe or socket has a descriptor and no name.
    let file = real.starts_with('/') && !harmless(&real);
    Some(if file { real } else { path.to_owned() })
}

impl Accesses {
    /// What the events of a check started in `start` did.
    pub fn of(events: &[Event], start: &str) -> Self {
        let mut folders = Folders::new(events, start);
        let mut accesses = Self::default();
        // The check's own first process has no call that started it.
        if let Some(Event::Call(first)) = events.iter().find(|e| matches!(e, Event::Call(_))) {
            folders.index(first.pid);
        }
        for event in events {
            if let Event::Call(call) = event {
                accesses.call(call, &mut folders);
            }
        }
        accesses
    }

    /// Notes a reason with the call's name and, at most, the address
    /// or path it used: an argument may hold what the check sent.
    fn refuse(&mut self, reason: Reason, call: &Call) {
        self.refuse_at(reason, call, "");
    }

    fn refuse_at(&mut self, reason: Reason, call: &Call, at: &str) {
        let detail = format!("{} {at}", call.name);
        self.not_stored
            .insert(NotStored::new(reason, detail.trim_end()));
    }

    fn call(&mut self, call: &Call, folders: &mut Folders) {
        if !folders.knows(call.pid) {
            let process = format!("process {}", call.pid);
            self.not_stored
                .insert(NotStored::new(Reason::TraceUnreadable, process));
        }
        let folder = folders.index(call.pid);
        match call.name.as_str() {
            // The child stands where its parent stands now, however
            // late its first call is seen.
            name if CLONES.contains(&name) => {
                if let Some(child) = call.value() {
                    folders.index(child);
                }
            }
            name if NAMELESS.contains(&name) => {}
            name if SIGNALS.contains(&name) => self.signal(call, folders),
            // A descriptor names the target, and the trace not whose it is.
            "pidfd_send_signal" => self.refuse(Reason::ServiceCall, call),
            "bind" | "connect" => self.reach(call, &folders.all[folder]),
            "sendto" | "sendmsg" | "sendmmsg" => {
                if address(call).is_some() {
                    self.reach(call, &folders.all[folder]);
                }
            }
            "ptrace" => self.refuse(Reason::TracedItself, call),
            "io_uring_setup" if call.succeeded() => self.refuse(Reason::IoUring, call),
            "open_by_handle_at" if call.succeeded() => self.refuse(Reason::HandleOpen, call),
            "io_uring_setup" | "open_by_handle_at" => {}
            "getdents64" | "getdents" => self.list(call),
            "fchdir" => self.stand(call, folders, folder),
            name => match paths(name) {
                Some(paths) => {
                    for &path in paths {
                        self.path(call, path, folders, folder);
                    }
                }
                None => self.refuse(Reason::TraceUnreadable, call),
            },
        }
    }

    /// An address leaves the check, so something outside it may answer
    /// for a file, whether or not the call got through. A netlink
    /// address is the kernel's own, and an unspecified one only ends a
    /// connection. A unix socket nothing has is a name like any other.
    fn reach(&mut self, call: &Call, folder: &str) {
        let Some(Address { family, path }) = address(call) else {
            return self.refuse(Reason::TraceUnreadable, call);
        };
        if family.starts_with("AF_NETLINK") || family.starts_with("AF_UNSPEC") {
            return;
        }
        let path = path.map(|path| absolute(folder, &path));
        match &path {
            Some(path) if call.name != "bind" && call.result.contains("ENOENT") => {
                self.saw(path, call);
            }
            _ => {
                let at = format!("{family} {}", path.as_deref().unwrap_or(""));
                self.refuse_at(Reason::ServiceCall, call, &at);
            }
        }
    }

    /// A signal to a process the check did not start asks or changes
    /// something outside it. Zero is the
    /// check's own group.
    fn signal(&mut self, call: &Call, folders: &Folders) {
        let target = call.args.first().and_then(|a| a.parse::<i64>().ok());
        let own = target.is_some_and(|pid| {
            // -1 is every process of the machine.
            pid == 0
                || pid != -1
                    && u32::try_from(pid.unsigned_abs()).is_ok_and(|pid| folders.knows(pid))
        });
        if !own {
            self.refuse(Reason::ServiceCall, call);
        }
    }

    fn list(&mut self, call: &Call) {
        match call.args.first().and_then(|a| annotation(a)) {
            Some(folder) if call.succeeded() => {
                self.listed.insert(folder);
            }
            Some(_) => {}
            None => self.refuse(Reason::TraceUnreadable, call),
        }
    }

    fn stand(&mut self, call: &Call, folders: &mut Folders, folder: usize) {
        match call.args.first().and_then(|a| annotation(a)) {
            Some(to) if call.succeeded() => folders.all[folder] = to,
            Some(_) => {}
            None => self.refuse(Reason::TraceUnreadable, call),
        }
    }

    fn path(&mut self, call: &Call, path: Path, folders: &mut Folders, folder: usize) {
        let (dirfd, at, role) = path;
        let Some(arg) = call.args.get(at) else {
            return self.refuse(Reason::TraceUnreadable, call);
        };
        // A call on the descriptor itself passes no name.
        if arg == "NULL" {
            return;
        }
        let Some(name) = string(arg) else {
            return self.refuse(Reason::TraceUnreadable, call);
        };
        let base = match dirfd.map(|i| call.args.get(i).map(String::as_str)) {
            // Only the bare word stands for the process's folder.
            None | Some(Some("AT_FDCWD")) => folders.all[folder].clone(),
            Some(held) => match held.and_then(annotation) {
                Some(base) => base,
                None => return self.refuse(Reason::TraceUnreadable, call),
            },
        };
        let full = absolute(&base, &name);
        // A pipe or socket has a descriptor and no name.
        if !full.starts_with('/') {
            return;
        }
        let full = followed(&full, &folders.all[folder]);
        match role {
            Role::Look => self.saw(&full, call),
            Role::Open => self.open(&full, call, at),
            Role::Exec => self.exec(full, call),
            Role::Move => {
                self.saw(&full, call);
                if call.succeeded() {
                    folders.all[folder] = full;
                }
            }
            Role::Make => self.make(full, call),
            Role::Remove => self.remove(&full, call),
        }
    }

    /// Notes a use of `path`, keeping what the first one found.
    fn saw(&mut self, path: &str, call: &Call) {
        let missing = call.result.contains("ENOENT") || call.result.contains("ENOTDIR");
        let there = if call.succeeded() || call.result.contains("EEXIST") {
            Some(true)
        } else {
            missing.then_some(false)
        };
        let seen = self.names.entry(path.to_owned()).or_default();
        // What a later use finds may be what the check made.
        if !self.unsure.contains(path) {
            *seen = seen.or(there);
        }
    }

    fn open(&mut self, path: &str, call: &Call, at: usize) {
        let flags = call.args.get(at + 1).map_or("", String::as_str);
        if call.succeeded() && flags.contains("O_TMPFILE") {
            return self.saw(path, call);
        }
        let Some(real) = reached(path, flags, call) else {
            return self.refuse_at(Reason::TraceUnreadable, call, path);
        };
        let path = real.as_str();
        let creates = flags.contains("O_TRUNC") || flags.contains("O_EXCL");
        if call.succeeded() && creates {
            self.written.insert(path.to_owned());
            return self.make(path.to_owned(), call);
        }
        let reads = !["O_WRONLY", "O_DIRECTORY", "O_PATH"]
            .iter()
            .any(|f| flags.contains(f));
        let found = self.names.get(path).copied().flatten();
        if call.succeeded() && flags.contains("O_CREAT") && found != Some(true) {
            if found == Some(false) {
                self.make(path.to_owned(), call);
            } else {
                self.names.entry(path.to_owned()).or_default();
                self.unsure.insert(path.to_owned());
                self.changed.insert(holder(path).to_owned());
            }
        } else {
            self.saw(path, call);
        }
        let file = !["O_DIRECTORY", "O_PATH"].iter().any(|f| flags.contains(f));
        if call.succeeded() && reads {
            self.opened.insert(path.to_owned());
        } else if call.succeeded() && file {
            self.written.insert(path.to_owned());
        }
    }

    fn exec(&mut self, path: String, call: &Call) {
        self.saw(&path, call);
        if call.succeeded() {
            self.programs.insert(path);
        }
    }

    fn make(&mut self, path: String, call: &Call) {
        if !call.succeeded() {
            return self.saw(&path, call);
        }
        self.changed.insert(holder(&path).to_owned());
        self.replaced(&path, call);
        if self.names.get(&path) == Some(&Some(true)) {
            return;
        }
        // Some calls succeed only where nothing had the name, which a
        // tree that has it would answer differently.
        let only_new = match call.name.as_str() {
            "creat" | "rename" | "renameat" | "renameat2" => false,
            "open" | "openat" | "openat2" => call.args.iter().any(|a| a.contains("O_EXCL")),
            _ => true,
        };
        if only_new {
            self.names.entry(path.clone()).or_insert(Some(false));
        }
        self.outputs.insert(path);
    }

    fn remove(&mut self, path: &str, call: &Call) {
        self.saw(path, call);
        if call.succeeded() {
            self.changed.insert(holder(path).to_owned());
            self.replaced(path, call);
        }
    }

    /// Refuses the loss of a name before it was told whether the check
    /// made it.
    fn replaced(&mut self, path: &str, call: &Call) {
        if self.unsure.contains(path) {
            self.refuse_at(Reason::TraceUnreadable, call, path);
        }
    }
}

#[cfg(test)]
mod tests;
