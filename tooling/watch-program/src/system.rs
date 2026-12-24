//! The names of the running system: `/proc`, `/sys` and `/dev`.

use std::path::Path;

use crate::observe::absolute;

/// Names whose contents are the running system's, not a file's.
pub fn volatile(path: &str) -> bool {
    ["/proc", "/sys", "/dev"]
        .iter()
        .any(|root| Path::new(path).starts_with(root))
}

/// Devices whose reads hold no file of the machine's, and the names of
/// the check's own descriptors.
pub fn harmless(path: &str) -> bool {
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

/// Whether `path` is a link to what a process has open, runs or stands
/// in. Only the kernel can follow it, and only while that process runs.
pub fn leads_out(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    let of_process = match &parts[..] {
        ["dev", "stdin" | "stdout" | "stderr"] | ["dev", "fd", _] => return true,
        ["proc", _, "task", _, rest @ ..] | ["proc", _, rest @ ..] => rest,
        _ => return false,
    };
    matches!(
        of_process,
        ["cwd" | "root" | "exe"] | ["fd" | "map_files", _]
    )
}

/// `name` as a process that stands in `folder` uses it, with `/proc`'s
/// link to that folder, or to the process's root, followed.
pub fn followed(name: &str, folder: &str) -> String {
    let own = ["/proc/self/", "/proc/thread-self/"];
    let under = own.iter().find_map(|process| name.strip_prefix(process));
    let (link, rest) = under.map_or(("", ""), |under| {
        under.split_once('/').unwrap_or((under, ""))
    });
    let rest = rest.trim_start_matches('/');
    match link {
        "cwd" => absolute(folder, rest),
        "root" => absolute("/", rest),
        _ => name.to_owned(),
    }
}

#[cfg(test)]
mod tests;
