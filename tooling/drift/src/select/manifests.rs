//! The workspace's crates and what each depends on, read from their
//! manifests by the line. Anything this reader does not read is an
//! error, never a dependency left out.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use super::SelectError;

/// One crate of the workspace: its directory, ending in `/`, and the
/// workspace crates it names.
#[derive(Debug, Default)]
struct Member {
    dir: String,
    normal: Vec<String>,
    dev: Vec<String>,
}

/// The crates of the workspace, by package name.
#[derive(Debug)]
pub(super) struct Workspace {
    members: BTreeMap<String, Member>,
}

/// Which names of `[workspace.dependencies]` are crates of the
/// workspace.
type Shared = BTreeMap<String, bool>;

fn read(root: &Path, file: &str) -> Result<String, SelectError> {
    fs::read_to_string(root.join(file)).map_err(|source| SelectError::Io {
        file: file.to_owned(),
        source,
    })
}

fn unresolved(what: impl Into<String>) -> SelectError {
    SelectError::Unresolved(what.into())
}

/// Each line of `body` that is not blank or a comment, under its
/// section's name, a value that runs over several lines as its first.
fn entries(body: &str) -> Vec<(String, String)> {
    let mut section = String::new();
    let mut open = 0_usize;
    let mut found = Vec::new();
    for line in body.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let opens = line.matches(['[', '{']).count();
        let closes = line.matches([']', '}']).count();
        if open == 0 && line.starts_with('[') {
            line.trim_matches(['[', ']']).clone_into(&mut section);
            found.push((section.clone(), String::new()));
            continue;
        }
        if open == 0 {
            found.push((section.clone(), line.to_owned()));
        }
        open = (open + opens).saturating_sub(closes);
    }
    found
}

/// The key of `line`, up to its `.` or `=`, when it is a `key = value`.
fn key(line: &str) -> Option<&str> {
    let (left, _) = line.split_once('=')?;
    let name = left.trim().split('.').next()?;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    (!name.is_empty() && name.chars().all(plain)).then_some(name)
}

/// Whether `line` sets `field`, as `field = ` of an inline table or
/// `key.field = `.
fn sets(line: &str, field: &str) -> bool {
    line.split([',', '{', '.']).any(|part| {
        part.trim()
            .strip_prefix(field)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    })
}

/// The directories `members` of the root manifest names.
fn member_dirs(root: &Path, manifest: &str) -> Result<Vec<String>, SelectError> {
    let line = entries(manifest)
        .into_iter()
        .find(|(s, l)| s == "workspace" && key(l) == Some("members"))
        .ok_or_else(|| unresolved("Cargo.toml: no workspace members"))?
        .1;
    let mut dirs = Vec::new();
    for pattern in line.split('"').skip(1).step_by(2) {
        let parent = pattern
            .strip_suffix("/*")
            .ok_or_else(|| unresolved(format!("Cargo.toml: members {pattern} is not dir/*")))?;
        let io = |source: io::Error| SelectError::Io {
            file: parent.to_owned(),
            source,
        };
        for entry in fs::read_dir(root.join(parent)).map_err(io)? {
            let name = entry.map_err(io)?.file_name();
            let dir = format!("{parent}/{}/", name.to_string_lossy());
            if root.join(&dir).join("Cargo.toml").is_file() {
                dirs.push(dir);
            }
        }
    }
    Ok(dirs)
}

/// The section a dependency table of kind `dev` or not is, `None` for
/// any other section.
fn dependency_section(section: &str) -> Option<bool> {
    let kind = match section.strip_prefix("target.") {
        Some(rest) => rest.rsplit('.').next().unwrap_or(rest),
        None => section,
    };
    match kind {
        "dependencies" | "build-dependencies" => Some(false),
        "dev-dependencies" => Some(true),
        _ => None,
    }
}

/// Reads the manifest of the crate in `dir`: its package name and the
/// workspace crates it names.
fn member(root: &Path, dir: String, shared: &Shared) -> Result<(String, Member), SelectError> {
    let file = format!("{dir}Cargo.toml");
    let mut name = None;
    let mut found = Member {
        dir,
        ..Member::default()
    };
    for (section, line) in entries(&read(root, &file)?) {
        if section == "package" && key(&line) == Some("name") {
            name = line.split('"').nth(1).map(str::to_owned);
        }
        if section.contains("dependencies.") && !section.starts_with("target.'") {
            return Err(unresolved(format!("{file}: [{section}] is not read")));
        }
        let Some(dev) = dependency_section(&section) else {
            continue;
        };
        if line.is_empty() {
            continue;
        }
        if let Some(dep) = dependency(&file, &line, shared)? {
            let list = if dev {
                &mut found.dev
            } else {
                &mut found.normal
            };
            list.push(dep);
        }
    }
    let name = name.ok_or_else(|| unresolved(format!("{file} names no package")))?;
    Ok((name, found))
}

/// The workspace crate the dependency `line` of `file` names, none for
/// a dependency from outside the workspace.
fn dependency(file: &str, line: &str, shared: &Shared) -> Result<Option<String>, SelectError> {
    let name = key(line).ok_or_else(|| unresolved(format!("{file}: {line:?} is not read")))?;
    if let Some(field) = ["path", "package"].into_iter().find(|f| sets(line, f)) {
        return Err(unresolved(format!(
            "{file}: {name} sets {field}, which is not read"
        )));
    }
    if !sets(line, "workspace") {
        return Ok(None);
    }
    let local = shared
        .get(name)
        .ok_or_else(|| unresolved(format!("{file}: {name} is not in [workspace.dependencies]")))?;
    Ok(local.then(|| name.to_owned()))
}

impl Workspace {
    /// Reads the workspace at `root`.
    pub(super) fn read(root: &Path) -> Result<Self, SelectError> {
        let manifest = read(root, "Cargo.toml")?;
        let shared: Shared = entries(&manifest)
            .iter()
            .filter(|(s, _)| s == "workspace.dependencies")
            .filter_map(|(_, l)| key(l).map(|k| (k.to_owned(), sets(l, "path"))))
            .collect();
        let members = member_dirs(root, &manifest)?
            .into_iter()
            .map(|dir| member(root, dir, &shared))
            .collect::<Result<_, _>>()?;
        Ok(Self { members })
    }

    fn member(&self, package: &str) -> Result<&Member, SelectError> {
        self.members
            .get(package)
            .ok_or_else(|| unresolved(format!("no crate of the workspace is {package}")))
    }

    /// The directories of the crates `package` is built and tested
    /// from: its own, those of its dependencies and dev-dependencies,
    /// and those of their dependencies.
    pub(super) fn dirs(&self, package: &str) -> Result<Vec<String>, SelectError> {
        let own = self.member(package)?;
        let mut seen = BTreeSet::from([package]);
        let mut next: Vec<&str> = own
            .normal
            .iter()
            .chain(&own.dev)
            .map(String::as_str)
            .collect();
        let mut dirs = vec![own.dir.clone()];
        while let Some(name) = next.pop() {
            if seen.insert(name) {
                let found = self.member(name)?;
                dirs.push(found.dir.clone());
                next.extend(found.normal.iter().map(String::as_str));
            }
        }
        Ok(dirs)
    }
}
